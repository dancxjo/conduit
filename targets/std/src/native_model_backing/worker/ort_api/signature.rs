//! Reconcile the loaded API23 session with the fixed I/O bindings before warmup.
//! The digest-pinned graph and imported constraints remain mandatory. API23
//! alone cannot distinguish an absent shape from an explicitly scalar shape.
use super::{check, NativeBackingRefusal};
use crate::native_model_backing::Layout;
use ort_sys::*;
use std::{ffi::CStr, ptr};

const ELEMENT: ONNXTensorElementDataType =
    ONNXTensorElementDataType::ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT;

pub(super) fn element(layout: Layout, index: usize) -> ONNXTensorElementDataType {
    match layout.elements()[index] {
        conduit_data::TensorElement::F32 => ELEMENT,
        conduit_data::TensorElement::I64 => {
            ONNXTensorElementDataType::ONNX_TENSOR_ELEMENT_DATA_TYPE_INT64
        }
        _ => unreachable!("closed native scalar layouts"),
    }
}

fn check_counts(
    layout: Layout,
    inputs: usize,
    outputs: usize,
    initializers: usize,
) -> Result<(), NativeBackingRefusal> {
    if (inputs, outputs, initializers) == (layout.count(), layout.count(), 0) {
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
    expected: ONNXTensorElementDataType,
    element: ONNXTensorElementDataType,
    rank: usize,
) -> Result<(), NativeBackingRefusal> {
    if element == expected && rank == 0 {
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
    layout: Layout,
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
        check_counts(layout, inputs, outputs, initializers)?;
        check(api, (api.GetAllocatorWithDefaultOptions)(&mut allocator))?;
    }
    if allocator.is_null() {
        return Err(NativeBackingRefusal::BackingPreparation);
    }
    for (output, expected, get_name, get_type) in [
        (
            false,
            layout.inputs(),
            api.SessionGetInputName,
            api.SessionGetInputTypeInfo,
        ),
        (
            true,
            layout.outputs(),
            api.SessionGetOutputName,
            api.SessionGetOutputTypeInfo,
        ),
    ] {
        for (index, &expected) in expected.iter().enumerate() {
            let mut name = ptr::null_mut();
            let mut info = ptr::null_mut();
            // Release each API-owned result even if the next query or comparison fails.
            unsafe {
                check(api, get_name(session, index, allocator, &mut name))?;
                if name.is_null() {
                    return Err(NativeBackingRefusal::BackingPreparation);
                }
                let checked_name = check_name(CStr::from_ptr(name), expected);
                check(api, (api.AllocatorFree)(allocator, name.cast()))?;
                checked_name?;
                check(api, get_type(session, index, &mut info))?;
                if info.is_null() {
                    return Err(NativeBackingRefusal::BackingPreparation);
                }
                let result = verify_tensor(api, info, element(layout, index), layout, output);
                (api.ReleaseTypeInfo)(info);
                result?;
            }
        }
    }
    Ok(())
}

unsafe fn verify_tensor(
    api: &OrtApi,
    info: *const OrtTypeInfo,
    expected: ONNXTensorElementDataType,
    layout: Layout,
    output: bool,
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
    if layout == Layout::Window {
        if rank != 2 || element != expected {
            return Err(NativeBackingRefusal::IdentityMismatch);
        }
        let mut dims = [0i64; 2];
        let mut symbols = [ptr::null(); 2];
        unsafe {
            check(api, (api.GetDimensions)(tensor, dims.as_mut_ptr(), 2))?;
            check(
                api,
                (api.GetSymbolicDimensions)(tensor, symbols.as_mut_ptr(), 2),
            )?;
        }
        let expected_dims = if output { [-1, 256] } else { [-1, -1] };
        if dims != expected_dims {
            return Err(NativeBackingRefusal::IdentityMismatch);
        }
        let names: &[&CStr] = if output {
            &[c"Ifse_dim_0"]
        } else {
            &[c"samples", c"channels"]
        };
        for (symbol, name) in symbols.iter().zip(names) {
            if symbol.is_null() {
                return Err(NativeBackingRefusal::IdentityMismatch);
            }
            // SAFETY: ORT owns each symbol until the type information is released.
            check_name(unsafe { CStr::from_ptr(*symbol) }, name)?;
        }
        return Ok(());
    }
    if output && layout == Layout::Expand {
        if rank != 1 || element != expected {
            return Err(NativeBackingRefusal::IdentityMismatch);
        }
        let mut dimension = 0;
        unsafe {
            check(api, (api.GetDimensions)(tensor, &mut dimension, 1))?;
        }
        return if dimension == Layout::EXPANDED as i64 {
            Ok(())
        } else {
            Err(NativeBackingRefusal::IdentityMismatch)
        };
    }
    if layout == Layout::Sequence {
        if rank != 1 || element != expected {
            return Err(NativeBackingRefusal::IdentityMismatch);
        }
        let mut dimension = 0i64;
        let mut symbol = ptr::null();
        unsafe {
            check(api, (api.GetDimensions)(tensor, &mut dimension, 1))?;
            check(api, (api.GetSymbolicDimensions)(tensor, &mut symbol, 1))?;
            if dimension != -1 || symbol.is_null() {
                return Err(NativeBackingRefusal::IdentityMismatch);
            }
            return check_name(CStr::from_ptr(symbol), c"sequence");
        }
    }
    check_scalar(expected, element, rank)
}

#[cfg(test)]
mod tests {
    use super::*;
    const INPUT: &CStr = c"x";
    const OUTPUT: &CStr = c"y";

    #[test]
    fn exact_ports_exclude_extras_missing_bindings_and_overridable_initializers() {
        assert_eq!(check_counts(Layout::Scalar, 1, 1, 0), Ok(()));
        assert_eq!(check_counts(Layout::Pair, 2, 2, 0), Ok(()));
        assert_eq!(
            check_counts(Layout::Pair, 1, 1, 0),
            Err(NativeBackingRefusal::IdentityMismatch)
        );
        for (inputs, outputs, initializers) in
            [(0, 1, 0), (1, 0, 0), (2, 1, 0), (1, 2, 0), (1, 1, 1)]
        {
            assert_eq!(
                check_counts(Layout::Scalar, inputs, outputs, initializers),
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
        assert_eq!(
            check_scalar(ELEMENT, ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT, 0),
            Ok(())
        );
        for (element, rank) in [
            (ELEMENT, 1),
            (ELEMENT, usize::MAX),
            (ONNX_TENSOR_ELEMENT_DATA_TYPE_INT32, 0),
            (ONNX_TENSOR_ELEMENT_DATA_TYPE_UNDEFINED, 0),
        ] {
            assert_eq!(
                check_scalar(ELEMENT, element, rank),
                Err(NativeBackingRefusal::IdentityMismatch)
            );
        }
    }
}
