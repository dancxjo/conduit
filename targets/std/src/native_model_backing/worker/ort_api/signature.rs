//! Reconcile the loaded API23 session with the fixed I/O bindings before warmup.
//! The digest-pinned graph and imported constraints remain mandatory. API23
//! alone cannot distinguish an absent shape from an explicitly scalar shape.
use super::{check, NativeBackingRefusal};
use ort_sys::*;
use std::{ffi::CStr, ptr};

pub(super) const INPUT: &CStr = c"x";
pub(super) const OUTPUT: &CStr = c"y";
pub(super) const ELEMENT: ONNXTensorElementDataType =
    ONNXTensorElementDataType::ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT;

fn check_counts(
    inputs: usize,
    outputs: usize,
    initializers: usize,
) -> Result<(), NativeBackingRefusal> {
    if (inputs, outputs, initializers) == (1, 1, 0) {
        Ok(())
    } else {
        Err(NativeBackingRefusal::IdentityMismatch)
    }
}

fn check_name(name: &CStr, expected: &CStr) -> Result<(), NativeBackingRefusal> {
    if name == expected {
        Ok(())
    } else {
        Err(NativeBackingRefusal::IdentityMismatch)
    }
}

fn check_scalar(
    element: ONNXTensorElementDataType,
    rank: usize,
) -> Result<(), NativeBackingRefusal> {
    if element == ELEMENT && rank == 0 {
        Ok(())
    } else {
        Err(NativeBackingRefusal::IdentityMismatch)
    }
}

// SAFETY: the caller retains the live API and its newly created session for
// the entire inspection. ORT owns the default allocator and the tensor view.
pub(super) unsafe fn verify(
    api: &OrtApi,
    session: *const OrtSession,
) -> Result<(), NativeBackingRefusal> {
    if session.is_null() {
        return Err(NativeBackingRefusal::BackingPreparation);
    }
    let (mut inputs, mut outputs, mut initializers) = (0, 0, 0);
    let mut allocator = ptr::null_mut();
    unsafe {
        check(api, (api.SessionGetInputCount)(session, &mut inputs))?;
        check(api, (api.SessionGetOutputCount)(session, &mut outputs))?;
        check(
            api,
            (api.SessionGetOverridableInitializerCount)(session, &mut initializers),
        )?;
        check_counts(inputs, outputs, initializers)?;
        check(api, (api.GetAllocatorWithDefaultOptions)(&mut allocator))?;
    }
    if allocator.is_null() {
        return Err(NativeBackingRefusal::BackingPreparation);
    }
    for (expected, get_name, get_type) in [
        (INPUT, api.SessionGetInputName, api.SessionGetInputTypeInfo),
        (
            OUTPUT,
            api.SessionGetOutputName,
            api.SessionGetOutputTypeInfo,
        ),
    ] {
        let mut name = ptr::null_mut();
        let mut info = ptr::null_mut();
        // Release each API-owned result even if the next query or comparison fails.
        unsafe {
            check(api, get_name(session, 0, allocator, &mut name))?;
            if name.is_null() {
                return Err(NativeBackingRefusal::BackingPreparation);
            }
            let checked_name = check_name(CStr::from_ptr(name), expected);
            check(api, (api.AllocatorFree)(allocator, name.cast()))?;
            checked_name?;
            check(api, get_type(session, 0, &mut info))?;
            if info.is_null() {
                return Err(NativeBackingRefusal::BackingPreparation);
            }
            let result = verify_tensor(api, info);
            (api.ReleaseTypeInfo)(info);
            result?;
        }
    }
    Ok(())
}

unsafe fn verify_tensor(
    api: &OrtApi,
    info: *const OrtTypeInfo,
) -> Result<(), NativeBackingRefusal> {
    let mut tensor = ptr::null();
    let mut element = ONNXTensorElementDataType::ONNX_TENSOR_ELEMENT_DATA_TYPE_UNDEFINED;
    let mut rank = usize::MAX;
    unsafe {
        check(api, (api.CastTypeInfoToTensorInfo)(info, &mut tensor))?;
        if tensor.is_null() {
            return Err(NativeBackingRefusal::IdentityMismatch);
        }
        check(api, (api.GetTensorElementType)(tensor, &mut element))?;
        check(api, (api.GetDimensionsCount)(tensor, &mut rank))?;
    }
    check_scalar(element, rank)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_ports_exclude_extras_missing_bindings_and_overridable_initializers() {
        assert_eq!(check_counts(1, 1, 0), Ok(()));
        for (inputs, outputs, initializers) in
            [(0, 1, 0), (1, 0, 0), (2, 1, 0), (1, 2, 0), (1, 1, 1)]
        {
            assert_eq!(
                check_counts(inputs, outputs, initializers),
                Err(NativeBackingRefusal::IdentityMismatch)
            );
        }
        assert_eq!(check_name(c"x", INPUT), Ok(()));
        assert_eq!(check_name(c"y", OUTPUT), Ok(()));
        for (actual, expected) in [
            (OUTPUT, INPUT),
            (INPUT, OUTPUT),
            (c"xx", INPUT),
            (c"Y", OUTPUT),
        ] {
            assert_eq!(
                check_name(actual, expected),
                Err(NativeBackingRefusal::IdentityMismatch)
            );
        }
    }

    #[test]
    fn a_single_element_vector_or_same_width_integer_is_not_a_float_scalar() {
        use ONNXTensorElementDataType::*;
        assert_eq!(check_scalar(ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT, 0), Ok(()));
        for (element, rank) in [
            (ELEMENT, 1),
            (ELEMENT, usize::MAX),
            (ONNX_TENSOR_ELEMENT_DATA_TYPE_INT32, 0),
            (ONNX_TENSOR_ELEMENT_DATA_TYPE_UNDEFINED, 0),
        ] {
            assert_eq!(
                check_scalar(element, rank),
                Err(NativeBackingRefusal::IdentityMismatch)
            );
        }
    }
}
