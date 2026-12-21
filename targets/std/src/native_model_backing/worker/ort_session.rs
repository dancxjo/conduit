//! Shared construction and identity checks for the optional CPU ORT session.
use super::super::{NativeBackingRefusal, NativeCpuProfile};
use ort_sys::*;
use sha2::{Digest, Sha256};
use std::{
    ffi::{CStr, CString},
    io::Read,
    os::fd::AsRawFd,
    ptr,
};

pub fn file_digest(path: &std::path::Path) -> Result<[u8; 32], NativeBackingRefusal> {
    let mut file = std::fs::File::open(path).map_err(|_| NativeBackingRefusal::Io)?;
    digest_file(&mut file)
}
fn digest_file(file: &mut std::fs::File) -> Result<[u8; 32], NativeBackingRefusal> {
    let mut digest = Sha256::new();
    let mut buf = [0u8; 8192];
    let mut total = 0u64;
    loop {
        let n = file.read(&mut buf).map_err(|_| NativeBackingRefusal::Io)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > 128 * 1024 * 1024 {
            return Err(NativeBackingRefusal::UnsupportedProfile);
        }
        digest.update(&buf[..n]);
    }
    Ok(digest.finalize().into())
}

/// Load once in the disposable execution domain. Graph custody and resource
/// admission belong to the worker before it calls this function.
pub(super) unsafe fn prepare_cpu_session(
    profile: &NativeCpuProfile,
    graph: &[u8],
) -> Result<(&'static OrtApi, *mut OrtSession), NativeBackingRefusal> {
    // Pin the verified inode across loading; replacement of the configured path
    // cannot substitute an unchecked runtime between hashing and dlopen.
    let mut runtime =
        std::fs::File::open(&profile.runtime_library).map_err(|_| NativeBackingRefusal::Io)?;
    if digest_file(&mut runtime)? != profile.runtime_sha256 {
        return Err(NativeBackingRefusal::IdentityMismatch);
    }
    let path = CString::new(format!("/proc/self/fd/{}", runtime.as_raw_fd()))
        .map_err(|_| NativeBackingRefusal::UnsupportedProfile)?;
    let library = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
    if library.is_null() {
        return Err(NativeBackingRefusal::UnsupportedProfile);
    }
    let symbol = unsafe { libc::dlsym(library, c"OrtGetApiBase".as_ptr()) };
    if symbol.is_null() {
        return Err(NativeBackingRefusal::UnsupportedProfile);
    }
    let entry: unsafe extern "system" fn() -> *const OrtApiBase =
        unsafe { std::mem::transmute(symbol) };
    let base = unsafe { entry().as_ref() }.ok_or(NativeBackingRefusal::UnsupportedProfile)?;
    let version = unsafe { (base.GetVersionString)() };
    if version.is_null() || unsafe { CStr::from_ptr(version) }.to_bytes() != b"1.23.2" {
        return Err(NativeBackingRefusal::UnsupportedProfile);
    }
    let api =
        unsafe { (base.GetApi)(23).as_ref() }.ok_or(NativeBackingRefusal::UnsupportedProfile)?;
    let mut env = ptr::null_mut();
    let mut options = ptr::null_mut();
    let mut session = ptr::null_mut();
    unsafe {
        check(
            api,
            (api.CreateEnv)(
                OrtLoggingLevel::ORT_LOGGING_LEVEL_ERROR,
                c"conduit-native-backing".as_ptr(),
                &mut env,
            ),
        )?;
        check(api, (api.CreateSessionOptions)(&mut options))?;
        check(api, (api.SetIntraOpNumThreads)(options, 1))?;
        check(api, (api.SetInterOpNumThreads)(options, 1))?;
        check(
            api,
            (api.SetSessionExecutionMode)(options, ExecutionMode::ORT_SEQUENTIAL),
        )?;
        check(
            api,
            (api.SetSessionGraphOptimizationLevel)(
                options,
                GraphOptimizationLevel::ORT_DISABLE_ALL,
            ),
        )?;
        check(api, (api.DisableCpuMemArena)(options))?;
        check(api, (api.DisableMemPattern)(options))?;
        check(
            api,
            (api.CreateSessionFromArray)(
                env,
                graph.as_ptr().cast(),
                graph.len(),
                options,
                &mut session,
            ),
        )?;
    }
    Ok((api, session))
}

pub(super) unsafe fn check(api: &OrtApi, status: OrtStatusPtr) -> Result<(), NativeBackingRefusal> {
    if status.0.is_null() {
        Ok(())
    } else {
        unsafe { (api.ReleaseStatus)(status.0) };
        Err(NativeBackingRefusal::BackingPreparation)
    }
}
