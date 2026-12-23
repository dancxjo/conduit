//! Reconcile each created tensor with its exact admitted slice before warmup.
use super::{check, NativeBackingRefusal, OrtApi, OrtValue};
use ort_sys::{
    ONNXTensorElementDataType as Element, OrtMemoryInfoDeviceType, OrtTensorTypeAndShapeInfo,
};
use std::{ffi::c_void, ptr};

fn check_shape(
    expected: Element,
    shape: &[i64],
    actual: Element,
    reported: &[i64],
) -> Result<(), NativeBackingRefusal> {
    if expected != actual || shape != reported || shape.iter().any(|&axis| axis <= 0) {
        return Err(NativeBackingRefusal::BackingPreparation);
    }
    Ok(())
}

// SAFETY: info is a live descriptor owned by verify for the entire query.
unsafe fn inspect_shape<T>(
    api: &OrtApi,
    info: *const OrtTensorTypeAndShapeInfo,
    inspect: impl FnOnce(Element, &[i64]) -> Result<T, NativeBackingRefusal>,
) -> Result<T, NativeBackingRefusal> {
    let mut element = Element::ONNX_TENSOR_ELEMENT_DATA_TYPE_UNDEFINED;
    let mut rank = usize::MAX;
    let mut dimensions = [0i64; conduit_data::MAXIMUM_TENSOR_RANK];
    unsafe {
        check(api, (api.GetTensorElementType)(info, &mut element))?;
        check(api, (api.GetDimensionsCount)(info, &mut rank))?;
    }
    let axes = dimensions
        .get_mut(..rank)
        .ok_or(NativeBackingRefusal::BackingPreparation)?;
    if !axes.is_empty() {
        unsafe {
            check(
                api,
                (api.GetDimensions)(info, axes.as_mut_ptr(), axes.len()),
            )?;
        }
    }
    inspect(element, axes)
}

fn check_region(
    expected: *mut c_void,
    bytes: usize,
    actual: *mut c_void,
    reported: usize,
) -> Result<(), NativeBackingRefusal> {
    if expected.is_null() || actual != expected || bytes == 0 || reported != bytes {
        return Err(NativeBackingRefusal::BackingPreparation);
    }
    Ok(())
}

// SAFETY: value is live through the query and owns its memory descriptor.
// Never dereference a device pointer as a CPU slice.
pub(super) unsafe fn require_cpu(
    api: &OrtApi,
    value: *mut OrtValue,
) -> Result<(), NativeBackingRefusal> {
    let mut memory = ptr::null();
    let mut device = OrtMemoryInfoDeviceType::OrtMemoryInfoDeviceType_GPU;
    unsafe {
        check(api, (api.GetTensorMemoryInfo)(value, &mut memory))?;
        if memory.is_null() {
            return Err(NativeBackingRefusal::BackingPreparation);
        }
        (api.MemoryInfoGetDeviceType)(memory, &mut device);
    }
    if device != OrtMemoryInfoDeviceType::OrtMemoryInfoDeviceType_CPU {
        return Err(NativeBackingRefusal::BackingPreparation);
    }
    Ok(())
}

/// Check the live CPU allocation after a synchronous Run, before reading it.
/// The caller keeps the numeric OrtValue alive and excludes concurrent writes.
/// A pre-bound output must still point at its exact prepared region.
pub(super) unsafe fn result_span(
    api: &OrtApi,
    value: *mut OrtValue,
    bytes: usize,
    bound: Option<*mut c_void>,
) -> Result<*mut c_void, NativeBackingRefusal> {
    use NativeBackingRefusal::InvalidOutput;
    if value.is_null() || bytes == 0 || bytes > isize::MAX as usize {
        return Err(InvalidOutput);
    }
    let mut actual = ptr::null_mut();
    let mut reported = 0;
    unsafe {
        require_cpu(api, value).map_err(|_| InvalidOutput)?;
        check(api, (api.GetTensorSizeInBytes)(value, &mut reported)).map_err(|_| InvalidOutput)?;
        check(api, (api.GetTensorMutableData)(value, &mut actual)).map_err(|_| InvalidOutput)?;
    }
    check_region(bound.unwrap_or(actual), bytes, actual, reported).map_err(|_| InvalidOutput)?;
    Ok(actual)
}

/// The value must be a live numeric tensor created by this API. Its backing
/// page remains owned by the worker. Query the concrete shape only during
/// preparation and release the temporary ORT descriptor on every result.
pub(super) unsafe fn verify(
    api: &OrtApi,
    value: *mut OrtValue,
    expected: *mut c_void,
    bytes: usize,
    element: Element,
    shape: &[i64],
) -> Result<(), NativeBackingRefusal> {
    if value.is_null() {
        return Err(NativeBackingRefusal::BackingPreparation);
    }
    let mut actual = ptr::null_mut();
    let mut reported = 0;
    unsafe {
        require_cpu(api, value)?;
        check(api, (api.GetTensorMutableData)(value, &mut actual))?;
        check(api, (api.GetTensorSizeInBytes)(value, &mut reported))?;
    }
    check_region(expected, bytes, actual, reported)?;
    unsafe {
        with_shape(api, value, |actual, axes| {
            check_shape(element, shape, actual, axes)
        })
    }
}

// SAFETY: value is a live numeric tensor. The callback cannot retain the
// descriptor or borrow the local dimensions beyond this inspection.
pub(super) unsafe fn with_shape<T>(
    api: &OrtApi,
    value: *mut OrtValue,
    inspect: impl FnOnce(Element, &[i64]) -> Result<T, NativeBackingRefusal>,
) -> Result<T, NativeBackingRefusal> {
    let mut info = ptr::null_mut();
    unsafe {
        check(api, (api.GetTensorTypeAndShape)(value, &mut info))?;
    }
    if info.is_null() {
        return Err(NativeBackingRefusal::BackingPreparation);
    }
    let result = unsafe { inspect_shape(api, info, inspect) };
    unsafe { (api.ReleaseTensorTypeAndShapeInfo)(info) };
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_byte_counts_do_not_establish_tensor_shape_or_type() {
        use Element::*;
        let float = ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT;
        let int = ONNX_TENSOR_ELEMENT_DATA_TYPE_INT32;
        assert_eq!(check_shape(float, &[], float, &[]), Ok(()));
        assert_eq!(check_shape(float, &[16000, 1], float, &[16000, 1]), Ok(()));
        for (shape, actual, reported) in [
            (&[][..], float, &[1][..]),
            (&[1], float, &[]),
            (&[1, 256], float, &[256, 1]),
            (&[16000, 1], float, &[16000]),
            (&[1, 256], int, &[1, 256]),
            (&[-1], float, &[-1]),
            (&[0], float, &[0]),
        ] {
            assert_eq!(
                check_shape(float, shape, actual, reported),
                Err(NativeBackingRefusal::BackingPreparation)
            );
        }
    }

    #[test]
    fn active_shape_must_use_its_exact_region_without_padding_or_relocation() {
        let mut page = [0_u64; 4];
        let input = page.as_mut_ptr().cast();
        let output = page.as_mut_ptr().wrapping_add(2).cast();
        assert_eq!(check_region(output, 8, output, 8), Ok(()));
        assert_eq!(check_region(output, 16, output, 16), Ok(()));
        for (actual, bytes) in [(input, 8), (ptr::null_mut(), 8), (output, 16), (output, 4)] {
            assert_eq!(
                check_region(output, 8, actual, bytes),
                Err(NativeBackingRefusal::BackingPreparation)
            );
        }
    }
}
