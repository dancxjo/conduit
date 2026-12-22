//! Optional API23 bindings loaded from one caller-identified installed artifact.
mod signature;
mod storage;
use super::super::{NativeBackingRefusal, NativeCpuProfile};
use crate::native_model_backing::{Layout, MAX_PAYLOAD, MAX_PORTS};
use ort_sys::*;
use sha2::{Digest, Sha256};
use signature::Signature;
use std::{
    ffi::{CStr, CString},
    io::Read,
    os::fd::AsRawFd,
    ptr,
};
struct Bindings {
    input: [*mut OrtValue; MAX_PORTS],
    output: [*mut OrtValue; MAX_PORTS],
}
pub struct NativeSession {
    api: &'static OrtApi,
    session: *mut OrtSession,
    layout: Layout,
    bindings: Box<[Bindings]>,
    io: *mut u8,
    output_base: *mut u8,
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
// The disposable worker owns the API, library, environment and session
// until process exit. Opening a session does not authorize a Run.
unsafe fn open_cpu_session(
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
    if session.is_null() {
        return Err(NativeBackingRefusal::BackingPreparation);
    }
    Ok((api, session))
}
impl NativeSession {
    pub unsafe fn prepare(
        profile: &NativeCpuProfile,
        graph: &[u8],
        layout: Layout,
        io: *mut u8,
    ) -> Result<Self, NativeBackingRefusal> {
        let regions = layout.tensor_regions()?;
        regions.span(io.addr())?;
        if layout != Layout::Window && layout.bytes() > MAX_PAYLOAD {
            return Err(NativeBackingRefusal::UnsupportedProfile);
        }
        // SAFETY: the worker mapped the exact checked span for this layout.
        let output_base = unsafe { io.add(regions.output_start()) };
        let (api, session) = unsafe { open_cpu_session(profile, graph)? };
        let mut memory = ptr::null_mut();
        let mut bindings = Vec::with_capacity(layout.widths().len());
        unsafe {
            signature::verify(api, session, layout)?;
            check(
                api,
                (api.CreateCpuMemoryInfo)(
                    OrtAllocatorType::OrtArenaAllocator,
                    OrtMemType::OrtMemTypeDefault,
                    &mut memory,
                ),
            )?;
            // Shape specializations share one I/O mapping. The worker has exactly
            // one in-flight call, and selects only one set of bindings per Run.
            for &width in layout.widths() {
                let mut input = [ptr::null_mut(); MAX_PORTS];
                let mut output = [ptr::null_mut(); MAX_PORTS];
                for (index, slot) in input.iter_mut().chain(output.iter_mut()).enumerate() {
                    let elements = if index >= MAX_PORTS {
                        layout.output_elements()
                    } else {
                        layout.elements()
                    };
                    if index % MAX_PORTS >= elements.len() {
                        continue;
                    }
                    let port = index % MAX_PORTS;
                    let is_output = index >= MAX_PORTS;
                    let extent = if is_output {
                        layout.output_width(width)
                    } else {
                        width
                    };
                    let range = if is_output {
                        layout.output_range(port, extent)
                    } else {
                        layout.active_range(port, extent)
                    };
                    let offset = regions.offset(
                        index >= MAX_PORTS,
                        range.clone(),
                        elements[port].byte_width() as usize,
                    )?;
                    let region = io.add(offset).cast();
                    *slot = signature::Binding {
                        symbols: if layout == Layout::Window {
                            if is_output {
                                &[(c"Ifse_dim_0", 1)]
                            } else {
                                &[(c"samples", 16000), (c"channels", 1)]
                            }
                        } else {
                            &[(c"sequence", width as i64)]
                        },
                    }
                    .create(
                        api,
                        memory,
                        layout.port(is_output, port),
                        region,
                        range.len(),
                    )?;
                }
                bindings.push(Bindings { input, output });
            }
        }
        // The disposable process owns these permanent prepared resources. OS teardown
        // releases them; graceful ORT session retirement is a separate contract.
        Ok(Self {
            api,
            session,
            layout,
            bindings: bindings.into_boxed_slice(),
            io,
            output_base,
        })
    }
    pub fn infer(&mut self, values: &[u8]) -> Result<&[u8], NativeBackingRefusal> {
        let count = self.layout.outputs().len();
        let mut input_names = [ptr::null(); MAX_PORTS];
        let mut output_names = [ptr::null(); MAX_PORTS];
        for (slot, name) in input_names.iter_mut().zip(self.layout.inputs()) {
            *slot = name.as_ptr();
        }
        for (slot, name) in output_names.iter_mut().zip(self.layout.outputs()) {
            *slot = name.as_ptr();
        }
        let bytes = values.len();
        let width = self.layout.width_for(bytes)?;
        let output_width = self.layout.output_width(width);
        let output_bytes = self.layout.output_payload_bytes(output_width);
        let binding = &self.bindings[self
            .layout
            .widths()
            .iter()
            .position(|&w| w == width)
            .ok_or(NativeBackingRefusal::InvalidInput)?];
        // SAFETY: preparation owns a prefaulted mapping with disjoint, aligned
        // input and output regions. Only the exact packed payload crosses ORT.
        unsafe {
            ptr::copy_nonoverlapping(values.as_ptr(), self.io, bytes);
            // Pre-fill each output with the complement of its expected
            // bytes so an unwritten port cannot pass even for an all-ones input.
            let output = std::slice::from_raw_parts_mut(self.output_base, output_bytes);
            if self.layout == Layout::Window {
                output.fill(0xff);
            } else {
                for i in 0..count {
                    let source =
                        &values[self.layout.active_range(self.layout.source_index(i), width)];
                    for (dst, src) in output[self.layout.output_range(i, output_width)]
                        .iter_mut()
                        .zip(source.iter().cycle())
                    {
                        *dst = !*src;
                    }
                }
            }
        }
        let inputs = binding.input.map(|p| p.cast_const());
        let mut outputs = binding.output;
        unsafe {
            check(
                self.api,
                (self.api.Run)(
                    self.session,
                    ptr::null(),
                    input_names.as_ptr(),
                    inputs.as_ptr(),
                    self.layout.inputs().len(),
                    output_names.as_ptr(),
                    count,
                    outputs.as_mut_ptr(),
                ),
            )?;
        }
        if outputs != binding.output {
            return Err(NativeBackingRefusal::InvalidOutput);
        }
        for (port, &value) in outputs[..count].iter().enumerate() {
            let range = self.layout.output_range(port, output_width);
            // SAFETY: preparation admitted each range in this mapping.
            // Run has returned and the original bindings remain live.
            unsafe {
                storage::result_span(
                    self.api,
                    value,
                    range.len(),
                    Some(self.output_base.add(range.start).cast()),
                )?;
            }
        }
        // SAFETY: every active output still covers its exact CPU region.
        // The worker owns the mapping for the session lifetime. Borrowing
        // the session prevents another Run while the reply is being packed.
        let output = unsafe { std::slice::from_raw_parts(self.output_base, output_bytes) };
        if self.layout == Layout::Window && !self.layout.valid_output(output) {
            return Err(NativeBackingRefusal::InvalidOutput);
        }
        Ok(output)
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
