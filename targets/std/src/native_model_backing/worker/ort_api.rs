//! Preallocated scalar profile over the shared CPU ORT session.
use super::super::{NativeBackingRefusal, NativeCpuProfile};
use super::ort_session::{check, prepare_cpu_session};
use ort_sys::*;
use std::ptr;

pub struct NativeSession {
    api: &'static OrtApi,
    session: *mut OrtSession,
    input: *mut OrtValue,
    output: *mut OrtValue,
    io: *mut f32,
}
impl NativeSession {
    pub unsafe fn prepare(
        profile: &NativeCpuProfile,
        graph: &[u8],
        io: *mut f32,
    ) -> Result<Self, NativeBackingRefusal> {
        let (api, session) = unsafe { prepare_cpu_session(profile, graph)? };
        let mut memory = ptr::null_mut();
        let mut input = ptr::null_mut();
        let mut output = ptr::null_mut();
        unsafe {
            check(
                api,
                (api.CreateCpuMemoryInfo)(
                    OrtAllocatorType::OrtArenaAllocator,
                    OrtMemType::OrtMemTypeDefault,
                    &mut memory,
                ),
            )?;
            check(
                api,
                (api.CreateTensorWithDataAsOrtValue)(
                    memory,
                    io.cast(),
                    4,
                    ptr::null(),
                    0,
                    ONNXTensorElementDataType::ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT,
                    &mut input,
                ),
            )?;
            check(
                api,
                (api.CreateTensorWithDataAsOrtValue)(
                    memory,
                    io.add(1).cast(),
                    4,
                    ptr::null(),
                    0,
                    ONNXTensorElementDataType::ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT,
                    &mut output,
                ),
            )?;
        }
        // The disposable process owns these permanent prepared resources. OS teardown
        // releases them; graceful ORT session retirement is a separate contract.
        Ok(Self {
            api,
            session,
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
            check(
                self.api,
                (self.api.Run)(
                    self.session,
                    ptr::null(),
                    input_names.as_ptr(),
                    inputs.as_ptr(),
                    1,
                    output_names.as_ptr(),
                    1,
                    outputs.as_mut_ptr(),
                ),
            )?;
        }
        if outputs[0] != self.output {
            return Err(NativeBackingRefusal::InvalidOutput);
        }
        Ok(unsafe { self.io.add(1).read() })
    }
}
