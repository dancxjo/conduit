//! Match semantic axes before advertising a native profile. Equal byte counts
//! do not imply interchangeable roles, shapes or dynamic bounds.
use crate::native_model_backing::Layout;
use conduit_ai::*;
use conduit_data::{TensorAxisRole, TensorElement};
use std::ffi::CStr;

#[derive(Clone, Copy)]
pub(crate) enum Extent {
    Fixed(u64),
    Bounded(u64, u64),
}

pub(crate) struct Port<'a> {
    pub name: &'a str,
    pub graph: &'a CStr,
    pub element: TensorElement,
    pub axes: &'a [(TensorAxisRole, Extent)],
    pub finite: bool,
}

impl Port<'_> {
    pub(super) fn installed(layout: Layout, output: bool, index: usize) -> Port<'static> {
        use TensorAxisRole::Feature;
        let (names, graphs, elements) = if output {
            (
                layout.output_names(),
                layout.outputs(),
                layout.output_elements(),
            )
        } else {
            (layout.names(), layout.inputs(), layout.elements())
        };
        Port {
            name: names[index],
            graph: graphs[index],
            element: elements[index].clone(),
            axes: match (layout, output) {
                (Layout::Window, false) => &[
                    (TensorAxisRole::Time, Extent::Fixed(16000)),
                    (TensorAxisRole::Channel, Extent::Fixed(1)),
                ],
                (Layout::Window, true) => &[
                    (TensorAxisRole::Batch, Extent::Fixed(1)),
                    (Feature, Extent::Fixed(256)),
                ],
                (Layout::Expand, true) => &[(Feature, Extent::Fixed(Layout::EXPANDED as u64))],
                (Layout::Sequence, _) => &[(Feature, Extent::Bounded(1, 2))],
                _ => &[],
            },
            finite: matches!(layout, Layout::Expand | Layout::Window),
        }
    }

    pub(crate) fn check(
        &self,
        port: &ModelPortConstraint,
        binding: &imported_onnx::ImportedPortBinding,
    ) -> Result<u64, ModelComputeRefusal> {
        use ModelComputeRefusal::UnsupportedShape;
        let ModelValueConstraint::Tensor(value) = &port.value else {
            return Err(UnsupportedShape);
        };
        let tensor = value.constraint();
        if binding.semantic_port != self.name
            || binding.graph_name.as_bytes() != self.graph.to_bytes()
            || port.identity.get() != self.name
            || port.semantic_kind.get() != "data/tensor@1"
            || port.presence != ModelPortPresence::Required
            || tensor.elements.get().as_slice() != std::slice::from_ref(&self.element)
            || tensor.axes.get().len() != self.axes.len()
            || (self.finite && tensor.numeric_policy != ModelTensorNumericPolicy::FiniteOnly)
        {
            return Err(UnsupportedShape);
        }
        let mut bytes = self.element.byte_width();
        for (actual, (role, expected)) in tensor.axes.get().iter().zip(self.axes) {
            if actual.role != *role {
                return Err(UnsupportedShape);
            }
            let maximum = match (&actual.dimension, *expected) {
                (ModelDimensionConstraint::Fixed(v), Extent::Fixed(n))
                    if n > 0 && *v.value() == n =>
                {
                    n
                }
                (ModelDimensionConstraint::Bounded(v), Extent::Bounded(lo, hi))
                    if lo > 0 && lo <= hi && *v.minimum() == lo && *v.maximum() == hi =>
                {
                    hi
                }
                _ => return Err(UnsupportedShape),
            };
            bytes = bytes.checked_mul(maximum).ok_or(UnsupportedShape)?;
        }
        if tensor.maximum_bytes != bytes {
            return Err(UnsupportedShape);
        }
        Ok(bytes)
    }
}
