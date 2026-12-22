//! Optional API23 bindings loaded from one caller-identified installed artifact.
use super::super::{NativeBackingRefusal, NativeCpuProfile};
use ort_sys::*;
pub(super) mod ryan;
use sha2::{Digest, Sha256};
use std::{
    ffi::{CStr, CString},
    io::Read,
    os::fd::AsRawFd,
    ptr,
};
pub struct NativeSession {
    // The worker is disposable. Teardown must not call ORT after memory freeze.
    ort: std::mem::ManuallyDrop<NativeOrt>,
    input: *mut OrtValue,
    output: *mut OrtValue,
    io: *mut f32,
}
pub(super) struct NativeOrt {
    api: &'static OrtApi,
    env: *mut OrtEnv,
    options: *mut OrtSessionOptions,
    session: *mut OrtSession,
    memory: *mut OrtMemoryInfo,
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
impl NativeOrt {
    pub(super) unsafe fn prepare(
        profile: &NativeCpuProfile,
        graph: &[u8],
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
        let mut core = Self {
            api,
            env: ptr::null_mut(),
            options: ptr::null_mut(),
            session: ptr::null_mut(),
            memory: ptr::null_mut(),
        };
        unsafe {
            check(
                api,
                (api.CreateEnv)(
                    OrtLoggingLevel::ORT_LOGGING_LEVEL_ERROR,
                    c"conduit-native-backing".as_ptr(),
                    &mut core.env,
                ),
            )?;
            check(api, (api.CreateSessionOptions)(&mut core.options))?;
            check(api, (api.SetIntraOpNumThreads)(core.options, 1))?;
            check(api, (api.SetInterOpNumThreads)(core.options, 1))?;
            check(
                api,
                (api.SetSessionExecutionMode)(core.options, ExecutionMode::ORT_SEQUENTIAL),
            )?;
            check(
                api,
                (api.SetSessionGraphOptimizationLevel)(
                    core.options,
                    GraphOptimizationLevel::ORT_DISABLE_ALL,
                ),
            )?;
            check(api, (api.DisableCpuMemArena)(core.options))?;
            check(api, (api.DisableMemPattern)(core.options))?;
            check(
                api,
                (api.CreateSessionFromArray)(
                    core.env,
                    graph.as_ptr().cast(),
                    graph.len(),
                    core.options,
                    &mut core.session,
                ),
            )?;
            check(
                api,
                (api.CreateCpuMemoryInfo)(
                    OrtAllocatorType::OrtArenaAllocator,
                    OrtMemType::OrtMemTypeDefault,
                    &mut core.memory,
                ),
            )?;
        }
        Ok(core)
    }

    unsafe fn tensor(
        &self,
        data: *mut std::ffi::c_void,
        bytes: usize,
        shape: &[i64],
        element: ONNXTensorElementDataType,
    ) -> Result<*mut OrtValue, NativeBackingRefusal> {
        let mut value = ptr::null_mut();
        let dimensions = if shape.is_empty() {
            ptr::null()
        } else {
            shape.as_ptr()
        };
        unsafe {
            check(
                self.api,
                (self.api.CreateTensorWithDataAsOrtValue)(
                    self.memory,
                    data,
                    bytes,
                    dimensions,
                    shape.len(),
                    element,
                    &mut value,
                ),
            )?;
        }
        Ok(value)
    }

    unsafe fn run(
        &self,
        input_names: &[*const std::ffi::c_char],
        inputs: &[*const OrtValue],
        output_names: &[*const std::ffi::c_char],
        outputs: &mut [*mut OrtValue],
    ) -> Result<(), NativeBackingRefusal> {
        if input_names.len() != inputs.len() || output_names.len() != outputs.len() {
            return Err(NativeBackingRefusal::InvalidInput);
        }
        unsafe {
            check(
                self.api,
                (self.api.Run)(
                    self.session,
                    ptr::null(),
                    input_names.as_ptr(),
                    inputs.as_ptr(),
                    inputs.len(),
                    output_names.as_ptr(),
                    outputs.len(),
                    outputs.as_mut_ptr(),
                ),
            )
        }
    }
}

impl Drop for NativeOrt {
    fn drop(&mut self) {
        unsafe {
            if !self.session.is_null() {
                (self.api.ReleaseSession)(self.session);
            }
            if !self.memory.is_null() {
                (self.api.ReleaseMemoryInfo)(self.memory);
            }
            if !self.options.is_null() {
                (self.api.ReleaseSessionOptions)(self.options);
            }
            if !self.env.is_null() {
                (self.api.ReleaseEnv)(self.env);
            }
        }
    }
}

impl NativeSession {
    pub unsafe fn prepare(
        profile: &NativeCpuProfile,
        graph: &[u8],
        io: *mut f32,
    ) -> Result<Self, NativeBackingRefusal> {
        let ort = unsafe { NativeOrt::prepare(profile, graph) }?;
        let element = ONNXTensorElementDataType::ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT;
        let input = unsafe { ort.tensor(io.cast(), 4, &[], element) }?;
        let output = match unsafe { ort.tensor(io.add(1).cast(), 4, &[], element) } {
            Ok(value) => value,
            Err(error) => {
                unsafe { (ort.api.ReleaseValue)(input) };
                return Err(error);
            }
        };
        Ok(Self {
            ort: std::mem::ManuallyDrop::new(ort),
            input,
            output,
            io,
        })
    }

    pub fn infer(&mut self, value: f32) -> Result<f32, NativeBackingRefusal> {
        unsafe {
            self.io.write(value);
            self.io.add(1).write(f32::NAN);
        }
        let inputs = [self.input.cast_const()];
        let mut outputs = [self.output];
        let input_names = [c"x".as_ptr()];
        let output_names = [c"y".as_ptr()];
        unsafe {
            self.ort
                .run(&input_names, &inputs, &output_names, &mut outputs)
        }?;
        if outputs[0] != self.output {
            return Err(NativeBackingRefusal::InvalidOutput);
        }
        Ok(unsafe { self.io.add(1).read() })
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
