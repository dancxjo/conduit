//! Optional API23 bindings loaded from one caller-identified installed artifact.
mod signature;
use super::super::{NativeBackingRefusal, NativeCpuProfile};
use crate::native_model_backing::{Layout, MAX_PORTS};
use ort_sys::*;
use sha2::{Digest, Sha256};
use std::{
    ffi::{CStr, CString},
    io::Read,
    os::fd::AsRawFd,
    ptr,
};
pub struct NativeSession {
    api: &'static OrtApi,
    session: *mut OrtSession,
    layout: Layout,
    input: [*mut OrtValue; MAX_PORTS],
    output: [*mut OrtValue; MAX_PORTS],
    io: *mut f32,
}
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
impl NativeSession {
    pub unsafe fn prepare(
        profile: &NativeCpuProfile,
        graph: &[u8],
        layout: Layout,
        io: *mut f32,
    ) -> Result<Self, NativeBackingRefusal> {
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
        let api = unsafe { (base.GetApi)(23).as_ref() }
            .ok_or(NativeBackingRefusal::UnsupportedProfile)?;
        let mut env = ptr::null_mut();
        let mut options = ptr::null_mut();
        let mut session = ptr::null_mut();
        let mut memory = ptr::null_mut();
        let mut input = [ptr::null_mut(); MAX_PORTS];
        let mut output = [ptr::null_mut(); MAX_PORTS];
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
            signature::verify(api, session, layout)?;
            check(
                api,
                (api.CreateCpuMemoryInfo)(
                    OrtAllocatorType::OrtArenaAllocator,
                    OrtMemType::OrtMemTypeDefault,
                    &mut memory,
                ),
            )?;
            // The prefaulted I/O page contains disjoint input and output slots.
            for (index, slot) in input.iter_mut().chain(output.iter_mut()).enumerate() {
                if index % MAX_PORTS >= layout.count() {
                    continue;
                }
                check(
                    api,
                    (api.CreateTensorWithDataAsOrtValue)(
                        memory,
                        io.add(index).cast(),
                        size_of::<f32>(),
                        ptr::null(),
                        0,
                        signature::ELEMENT,
                        slot,
                    ),
                )?;
            }
        }
        // The disposable process owns these permanent prepared resources. OS teardown
        // releases them; graceful ORT session retirement is a separate contract.
        Ok(Self {
            api,
            session,
            layout,
            input,
            output,
            io,
        })
    }
    pub fn infer(
        &mut self,
        values: [f32; MAX_PORTS],
    ) -> Result<[f32; MAX_PORTS], NativeBackingRefusal> {
        let count = self.layout.count();
        let mut input_names = [ptr::null(); MAX_PORTS];
        let mut output_names = [ptr::null(); MAX_PORTS];
        for i in 0..count {
            input_names[i] = self.layout.inputs()[i].as_ptr();
            output_names[i] = self.layout.outputs()[i].as_ptr();
            unsafe {
                self.io.add(i).write(values[i]);
                self.io.add(MAX_PORTS + i).write(f32::NAN);
            }
        }
        let inputs = self.input.map(|p| p.cast_const());
        let mut outputs = self.output;
        unsafe {
            check(
                self.api,
                (self.api.Run)(
                    self.session,
                    ptr::null(),
                    input_names.as_ptr(),
                    inputs.as_ptr(),
                    count,
                    output_names.as_ptr(),
                    count,
                    outputs.as_mut_ptr(),
                ),
            )?;
        }
        if outputs != self.output {
            return Err(NativeBackingRefusal::InvalidOutput);
        }
        let mut result = [0.; MAX_PORTS];
        for (i, v) in result[..count].iter_mut().enumerate() {
            *v = unsafe { self.io.add(MAX_PORTS + i).read() };
        }
        Ok(result)
    }
}
unsafe fn check(api: &OrtApi, status: OrtStatusPtr) -> Result<(), NativeBackingRefusal> {
    if status.0.is_null() {
        Ok(())
    } else {
        unsafe { (api.ReleaseStatus)(status.0) };
        Err(NativeBackingRefusal::BackingPreparation)
    }
}
