//! Exact tensor invocation for the pinned Ryan speech checkpoint.

use super::{check, NativeBackingRefusal, NativeOrt, OrtApi, OrtTensorTypeAndShapeInfo, OrtValue};
use ort_sys::ONNXTensorElementDataType;
use std::ptr;

pub(in crate::native_model_backing::worker) use crate::native_model_backing::profile::RYAN_MAXIMUM_WAVEFORM_FRAMES as MAX_FRAMES;
pub(in crate::native_model_backing::worker) use crate::native_model_backing::speech_tokens::TOKEN_LIMIT as MAX_TOKENS;

struct Values<'a, const N: usize>(&'a OrtApi, [*mut OrtValue; N]);
impl<const N: usize> Drop for Values<'_, N> {
    fn drop(&mut self) {
        for value in self.1 {
            if !value.is_null() {
                unsafe { (self.0.ReleaseValue)(value) };
            }
        }
    }
}

struct Shape<'a>(&'a OrtApi, *mut OrtTensorTypeAndShapeInfo);
impl Drop for Shape<'_> {
    fn drop(&mut self) {
        if !self.1.is_null() {
            unsafe { (self.0.ReleaseTensorTypeAndShapeInfo)(self.1) };
        }
    }
}

pub(in crate::native_model_backing::worker) fn run(
    ort: &NativeOrt,
    ids: &mut [i64],
    scales: &mut [f32; 3],
    output_bytes: &mut [u8],
) -> Result<usize, NativeBackingRefusal> {
    if ids.is_empty() || ids.len() > MAX_TOKENS || !scales.iter().all(|value| value.is_finite()) {
        return Err(NativeBackingRefusal::InvalidInput);
    }
    let mut length = ids.len() as i64;
    let int64 = ONNXTensorElementDataType::ONNX_TENSOR_ELEMENT_DATA_TYPE_INT64;
    let float = ONNXTensorElementDataType::ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT;
    let mut inputs = Values(ort.api, [ptr::null_mut(); 3]);
    let mut output = Values(ort.api, [ptr::null_mut(); 1]);
    let mut shape = Shape(ort.api, ptr::null_mut());
    unsafe {
        inputs.1[0] = ort.tensor(
            ids.as_mut_ptr().cast(),
            std::mem::size_of_val(ids),
            &[1, length],
            int64,
        )?;
        inputs.1[1] = ort.tensor((&mut length as *mut i64).cast(), 8, &[1], int64)?;
        inputs.1[2] = ort.tensor(
            scales.as_mut_ptr().cast(),
            std::mem::size_of_val(scales),
            &[3],
            float,
        )?;
        ort.run(
            &[
                c"input".as_ptr(),
                c"input_lengths".as_ptr(),
                c"scales".as_ptr(),
            ],
            &inputs.1.map(|value| value.cast_const()),
            &[c"output".as_ptr()],
            &mut output.1,
        )?;
        let value = output.1[0];
        if value.is_null() {
            return Err(NativeBackingRefusal::InvalidOutput);
        }
        check(
            ort.api,
            (ort.api.GetTensorTypeAndShape)(value, &mut shape.1),
        )?;
        let mut element = float;
        let mut rank = 0;
        check(
            ort.api,
            (ort.api.GetTensorElementType)(shape.1, &mut element),
        )?;
        check(ort.api, (ort.api.GetDimensionsCount)(shape.1, &mut rank))?;
        if element != float || rank != 4 {
            return Err(NativeBackingRefusal::InvalidOutput);
        }
        let mut dimensions = [0i64; 4];
        check(
            ort.api,
            (ort.api.GetDimensions)(shape.1, dimensions.as_mut_ptr(), rank),
        )?;
        let [1, 1, 1, frames] = dimensions else {
            return Err(NativeBackingRefusal::InvalidOutput);
        };
        let frames = usize::try_from(frames)
            .ok()
            .filter(|&frames| (1..=MAX_FRAMES).contains(&frames))
            .ok_or(NativeBackingRefusal::InvalidOutput)?;
        let mut count = 0;
        let mut data = ptr::null_mut();
        check(
            ort.api,
            (ort.api.GetTensorShapeElementCount)(shape.1, &mut count),
        )?;
        check(ort.api, (ort.api.GetTensorMutableData)(value, &mut data))?;
        if count != frames || data.is_null() || !data.cast::<f32>().is_aligned() {
            return Err(NativeBackingRefusal::InvalidOutput);
        }
        // The ORT value owns the allocation until the reply is copied.
        let samples = std::slice::from_raw_parts(data.cast::<f32>(), count);
        if !samples.iter().all(|sample| sample.is_finite()) {
            return Err(NativeBackingRefusal::InvalidOutput);
        }
        let reply = output_bytes
            .get_mut(..4 + frames * 4)
            .ok_or(NativeBackingRefusal::Capacity)?;
        let (header, storage) = reply.split_at_mut(4);
        header.copy_from_slice(&(frames as u32).to_le_bytes());
        for (chunk, sample) in storage.chunks_exact_mut(4).zip(samples) {
            chunk.copy_from_slice(&sample.to_le_bytes());
        }
        Ok(reply.len())
    }
}
