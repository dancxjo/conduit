//! Reconcile the loaded API23 session with the fixed I/O bindings before warmup.
//! The digest-pinned graph and imported constraints remain mandatory. API23
//! alone cannot distinguish an absent shape from an explicitly scalar shape.
use super::{check, NativeBackingRefusal};
use crate::native_model_backing::Layout;
use ort_sys::*;
use std::{ffi::CStr, ptr};

const ELEMENT: ONNXTensorElementDataType =
    ONNXTensorElementDataType::ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT;

pub(super) fn element(layout: Layout, output: bool, index: usize) -> ONNXTensorElementDataType {
    match (if output {
        layout.output_elements()
    } else {
        layout.elements()
    })[index]
    {
        conduit_data::TensorElement::F32 => ELEMENT,
        conduit_data::TensorElement::I64 => {
            ONNXTensorElementDataType::ONNX_TENSOR_ELEMENT_DATA_TYPE_INT64
        }
        _ => unreachable!("closed native scalar layouts"),
    }
}

// A signature describes the loaded graph only. It grants neither a
// concrete tensor extent nor admission to the executable profile set.
trait Signature: Copy {
    fn inputs(self) -> &'static [&'static CStr];
    fn outputs(self) -> &'static [&'static CStr];
    fn port(self, output: bool, index: usize) -> (ONNXTensorElementDataType, &'static [Axis]);
}
impl Signature for Layout {
    fn inputs(self) -> &'static [&'static CStr] {
        Layout::inputs(self)
    }
    fn outputs(self) -> &'static [&'static CStr] {
        Layout::outputs(self)
    }
    fn port(self, output: bool, index: usize) -> (ONNXTensorElementDataType, &'static [Axis]) {
        let axes: &'static [Axis] = match (self, output) {
            (Layout::Expand, true) => &[Axis::Fixed(Layout::EXPANDED as i64)],
            (Layout::Sequence, _) => &[Axis::Named(c"sequence")],
            (
                Layout::Duplicate | Layout::Scalar | Layout::Pair | Layout::Mixed | Layout::Expand,
                _,
            ) => &[],
        };
        (element(self, output, index), axes)
    }
}
fn check_counts(
    layout: impl Signature,
    inputs: usize,
    outputs: usize,
    initializers: usize,
) -> Result<(), NativeBackingRefusal> {
    if (inputs, outputs, initializers) == (layout.inputs().len(), layout.outputs().len(), 0) {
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
    unsafe { verify_ports(api, session, layout) }
}

unsafe fn verify_ports(
    api: &OrtApi,
    session: *const OrtSession,
    layout: impl Signature,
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
        #[cfg(test)]
        eprintln!("session inputs={inputs} outputs={outputs} initializers={initializers}");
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
                #[cfg(test)]
                eprintln!(
                    "output={output} port={index} name={:?}",
                    CStr::from_ptr(name)
                );
                let checked_name = check_name(CStr::from_ptr(name), expected);
                check(api, (api.AllocatorFree)(allocator, name.cast()))?;
                checked_name?;
                check(api, get_type(session, index, &mut info))?;
                if info.is_null() {
                    return Err(NativeBackingRefusal::BackingPreparation);
                }
                let (kind, axes) = layout.port(output, index);
                let result = verify_tensor(api, info, kind, axes);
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
    axes: &[Axis],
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
    #[cfg(test)]
    eprintln!("kind={element:?} rank={rank}");
    if axes.is_empty() {
        return check_scalar(expected, element, rank);
    }
    if element != expected || rank != axes.len() || rank > conduit_data::MAXIMUM_TENSOR_RANK {
        return Err(NativeBackingRefusal::IdentityMismatch);
    }
    let mut dimensions = [0i64; conduit_data::MAXIMUM_TENSOR_RANK];
    let mut symbols = [ptr::null(); conduit_data::MAXIMUM_TENSOR_RANK];
    // SAFETY: both buffers cover the checked rank. ORT owns the strings
    // until the caller releases the enclosing type information.
    unsafe {
        check(
            api,
            (api.GetDimensions)(tensor, dimensions.as_mut_ptr(), rank),
        )?;
        check(
            api,
            (api.GetSymbolicDimensions)(tensor, symbols.as_mut_ptr(), rank),
        )?;
    }
    for ((axis, dimension), symbol) in axes.iter().zip(dimensions).zip(symbols) {
        let name = (!symbol.is_null()).then(|| unsafe { CStr::from_ptr(symbol) });
        #[cfg(test)]
        eprintln!("extent={dimension} symbol={name:?}");
        axis.verify(dimension, name)?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Axis {
    Fixed(i64),
    Named(&'static CStr),
}

impl Axis {
    fn verify(self, extent: i64, name: Option<&CStr>) -> Result<(), NativeBackingRefusal> {
        // ORT can report an absent dim_param as a null or empty string.
        let symbol = name.filter(|value| !value.to_bytes().is_empty());
        let valid = match self {
            Self::Fixed(n) => n > 0 && extent == n && symbol.is_none(),
            Self::Named(expected) => extent == -1 && symbol == Some(expected),
        };
        valid
            .then_some(())
            .ok_or(NativeBackingRefusal::IdentityMismatch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const INPUT: &CStr = c"x";
    const OUTPUT: &CStr = c"y";

    #[test]
    fn mixed_axes_require_the_exact_symbol_or_positive_fixed_extent() {
        let batch = Axis::Named(c"batch_size");
        let time = Axis::Named(c"time");
        let channel = Axis::Fixed(1);
        let samples = Axis::Named(c"Unsqueezeoutput_dim_3");
        for (axis, extent, name) in [
            (batch, -1, Some(c"batch_size")),
            (time, -1, Some(c"time")),
            (channel, 1, None),
            (channel, 1, Some(c"")),
            (samples, -1, Some(c"Unsqueezeoutput_dim_3")),
        ] {
            assert_eq!(axis.verify(extent, name), Ok(()));
        }
        for (axis, extent, name) in [
            (batch, -1, Some(c"time")),
            (time, 1, Some(c"time")),
            (time, -1, None),
            (time, -1, Some(c"")),
            (channel, 1, Some(c"time")),
            (channel, -1, None),
            (Axis::Fixed(0), 0, None),
            (samples, -1, Some(c"Unsqueezeoutput_dim_2")),
        ] {
            assert_eq!(
                axis.verify(extent, name),
                Err(NativeBackingRefusal::IdentityMismatch)
            );
        }
    }

    #[test]
    fn exact_ports_exclude_extras_missing_bindings_and_overridable_initializers() {
        assert_eq!(check_counts(Layout::Scalar, 1, 1, 0), Ok(()));
        assert_eq!(check_counts(Layout::Duplicate, 1, 2, 0), Ok(()));
        for (inputs, outputs) in [(1, 1), (2, 2), (2, 1)] {
            assert_eq!(
                check_counts(Layout::Duplicate, inputs, outputs, 0),
                Err(NativeBackingRefusal::IdentityMismatch)
            );
        }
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

#[cfg(test)]
#[path = "checkpoint_test.rs"]
mod checkpoint_test;
