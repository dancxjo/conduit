//! Explicit native profile, exact imported checkpoint, and preparation-owned I/O.
use crate::native_model_backing::Layout;
use conduit_ai::{imported_back_admission::*, imported_onnx::*, onnx_metadata::OnnxOperator, *};
use conduit_core::ComputeServiceGuarantee;
use conduit_data::*;
use conduit_plot::rust_binding::{BoundedBytes, BoundedSequence};

pub(super) fn artifact(layout: Layout) -> &'static str {
    match layout {
        Layout::Window => "adapter/std-ort-1.23.2-cpu-window-f32@1",
        Layout::Expand => "adapter/std-ort-1.23.2-cpu-expand-f32@1",
        Layout::Scalar => "adapter/std-ort-1.23.2-cpu-inline-scalar-f32@1",
        Layout::Pair => "adapter/std-ort-1.23.2-cpu-inline-pair-f32@1",
        Layout::Mixed => "adapter/std-ort-1.23.2-cpu-inline-mixed@1",
        Layout::Sequence => "adapter/std-ort-1.23.2-cpu-bounded-i64@1",
    }
}
fn identity(layout: Layout) -> &'static str {
    match layout {
        Layout::Window => "std/ort-cpu-window-f32@1",
        Layout::Expand => "std/ort-cpu-expand-f32@1",
        Layout::Scalar => "std/ort-cpu-inline-scalar-f32@1",
        Layout::Pair => "std/ort-cpu-inline-pair-f32@1",
        Layout::Mixed => "std/ort-cpu-inline-mixed@1",
        Layout::Sequence => "std/ort-cpu-bounded-i64@1",
    }
}
fn determinism(layout: Layout) -> &'static str {
    match layout {
        Layout::Window => "cpu/f32-window@1",
        Layout::Expand => "deterministic/f32-expand@1",
        Layout::Scalar => "deterministic/ieee754-f32-identity@1",
        Layout::Pair => "deterministic/ieee754-f32-swap@1",
        Layout::Mixed => "deterministic/i64-f32-identity@1",
        Layout::Sequence => "deterministic/i64-sequence-identity@1",
    }
}
fn precision(layout: Layout) -> &'static str {
    match layout {
        Layout::Mixed => "tensor/i64-f32@1",
        Layout::Sequence => "tensor/i64@1",
        _ => "tensor/f32@1",
    }
}
fn elements(layout: Layout) -> Vec<TensorElement> {
    let mut elements = layout.elements().to_vec();
    elements.dedup();
    elements
}
pub(super) fn validate_model(
    model: &ImportedOnnxResource,
    layout: Layout,
) -> Result<(), ModelComputeRefusal> {
    let signature = model.resource().signature();
    if model.resource().artifact().precision_profile != precision(layout) {
        return Err(ModelComputeRefusal::UnsupportedShape);
    }
    for (output, ports, bindings, expected) in [
        (
            false,
            signature.inputs.get().as_slice(),
            &model.sidecar().inputs,
            layout.inputs(),
        ),
        (
            true,
            signature.outputs.get().as_slice(),
            &model.sidecar().outputs,
            layout.outputs(),
        ),
    ] {
        if ports.len() != layout.count() || bindings.len() != layout.count() {
            return Err(ModelComputeRefusal::UnsupportedShape);
        }
        let names = if output {
            layout.output_names()
        } else {
            layout.names()
        };
        for (index, port) in ports.iter().enumerate() {
            if bindings[index].semantic_port != names[index]
                || bindings[index].graph_name.as_bytes() != expected[index].to_bytes()
            {
                return Err(ModelComputeRefusal::UnsupportedShape);
            }
            let ModelValueConstraint::Tensor(value) = &port.value else {
                return Err(ModelComputeRefusal::UnsupportedShape);
            };
            let tensor = value.constraint();
            let rank = if output {
                layout.output_rank()
            } else {
                layout.rank()
            };
            let extent = if output && matches!(layout, Layout::Expand | Layout::Window) {
                layout.output_bytes()
            } else {
                layout.range(index).len()
            };
            if port.identity.get() != names[index]
                || port.semantic_kind.get() != "data/tensor@1"
                || port.presence != ModelPortPresence::Required
                || tensor.elements.get().as_slice() != [layout.elements()[index]]
                || tensor.axes.get().len() != rank
                || tensor.axes.get().iter().enumerate().any(|(axis_index,axis)| {
                    if layout == Layout::Window {
                        let (role,n) = match (output,axis_index) {
                            (false,0) => (TensorAxisRole::Time,16000),
                            (false,1) => (TensorAxisRole::Channel,1),
                            (true,0) => (TensorAxisRole::Batch,1),
                            (true,1) => (TensorAxisRole::Feature,256),
                            _ => return true,
                        };
                        return axis.role != role || !matches!(&axis.dimension,ModelDimensionConstraint::Fixed(v) if *v.value()==n);
                    }
                    axis.role != TensorAxisRole::Feature
                        || !match &axis.dimension {
                            ModelDimensionConstraint::Fixed(v) => {
                                layout == Layout::Expand && *v.value() == Layout::EXPANDED as u64
                            }
                            ModelDimensionConstraint::Bounded(v) => {
                                layout == Layout::Sequence && *v.minimum() == 1 && *v.maximum() == 2
                            }
                        }
                })
                || (matches!(layout,Layout::Expand|Layout::Window)
                    && tensor.numeric_policy != ModelTensorNumericPolicy::FiniteOnly)
                || tensor.maximum_bytes != extent as u64
            {
                return Err(ModelComputeRefusal::UnsupportedShape);
            }
        }
    }
    Ok(())
}
pub(super) const CPU_PROVIDER: &str = "CPUExecutionProvider";

pub(super) fn runtime(layout: Layout, digest: [u8; 32]) -> ModelComputeRuntimeIdentity {
    ModelComputeRuntimeIdentity {
        provider_name: CPU_PROVIDER.into(),
        runtime_name: "onnxruntime".into(),
        runtime_version: "1.23.2".into(),
        runtime_build_identity: digest.iter().map(|b| format!("{b:02x}")).collect(),
        adapter_artifact_identity: artifact(layout).into(),
        device_evidence: "linux-x86_64-glibc/cpu/sequential".into(),
        precision_profile: precision(layout).into(),
    }
}
pub(super) fn offer(layout: Layout, bytes: u64) -> ModelComputeOffer {
    ModelComputeOffer {
        identity: identity(layout).into(),
        supported_operations: vec![ModelComputeOperation::Inference],
        accepted_formats: vec![ONNX_FORMAT_PROFILE.into()],
        supported_elements: elements(layout),
        solver_profiles: vec![],
        determinism_profiles: vec![determinism(layout).into()],
        checkpoint_loading: false,
        checkpoint_writing: false,
        limits: ModelComputeLimits {
            maximum_model_bytes: layout.model_bytes() as u64,
            maximum_working_memory_bytes: bytes,
            maximum_device_memory_bytes: 0,
            maximum_input_bytes: layout.bytes() as _,
            maximum_output_bytes: layout.output_bytes() as _,
            maximum_batch_items: 1,
            maximum_rank: layout.output_rank() as _,
            maximum_in_flight: 1,
            maximum_queue_items: 1,
            maximum_queue_bytes: layout.bytes() as _,
            cancellation_supported: true,
            compute: ComputeCapacity {
                class: PortableComputeClass::GeneralCpu,
                minimum_lanes: 1,
                preferred_lanes: 1,
                maximum_lanes: 1,
                service: ComputeServiceGuarantee::Shared,
            },
        },
        cache_policy: ModelCachePolicy::NoCache,
    }
}
pub(super) fn requirement(layout: Layout, bytes: u64) -> ModelComputeRequirement {
    ModelComputeRequirement {
        operation: ModelComputeOperation::Inference,
        model_format: ONNX_FORMAT_PROFILE.into(),
        elements: elements(layout),
        rank: layout.output_rank() as _,
        model_bytes: layout.model_bytes() as u64,
        working_memory_bytes: bytes,
        device_memory_bytes: 0,
        input_bytes: layout.bytes() as _,
        output_bytes: layout.output_bytes() as _,
        batch_items: 1,
        compute_class: PortableComputeClass::GeneralCpu,
        minimum_lanes: 1,
        preferred_lanes: 1,
        maximum_lanes: 1,
        minimum_service: ComputeServiceGuarantee::Shared,
        solver_profile: None,
        determinism_profile: determinism(layout).into(),
        requires_checkpoint_load: false,
        requires_checkpoint_write: false,
    }
}
pub(super) fn output_template(layout: Layout, width: usize) -> NamedTensorBundle {
    let zeros = vec![0; layout.output_bytes()];
    let width = layout.output_width(width);
    let axes = match layout {
        Layout::Window => vec![
            (1, TensorAxisRole::Batch),
            (width as u64, TensorAxisRole::Feature),
        ],
        Layout::Sequence => vec![(width as u64, TensorAxisRole::Feature)],
        _ => Vec::new(),
    };
    NamedTensorBundle::from_values(
        layout
            .output_names()
            .iter()
            .enumerate()
            .map(|(index, name)| {
                let element = layout.elements()[index];
                let payload = &zeros[..layout.active_range(index, width).len()];
                NamedTensor {
                    name: (*name).into(),
                    value: TensorValue {
                        element,
                        dimensions: BoundedSequence::try_from_iter(axes.iter().map(|(n, _)| *n))
                            .unwrap(),
                        axes: BoundedSequence::try_from_iter(axes.iter().map(|(_, role)| {
                            TensorAxis {
                                role: role.clone(),
                                identity: None,
                                unit: None,
                            }
                        }))
                        .unwrap(),
                        content_digest: tensor_content_digest(payload),
                        backing: TensorBacking::Inline(
                            BoundedBytes::new(payload).expect("fixed tensor"),
                        ),
                    },
                }
            })
            .collect(),
    )
    .expect("fixed tensor template")
}
pub(super) fn exact(
    layout: Layout,
    model: &ImportedOnnxResource,
    runtime: &ModelComputeRuntimeIdentity,
) -> ExactImportedBackProfile {
    let opset = if layout == Layout::Window { 20 } else { 18 };
    let operators: &[&str] = match layout {
        Layout::Window => &[
            "Add",
            "Cast",
            "Concat",
            "Constant",
            "ConstantOfShape",
            "Conv",
            "Div",
            "Equal",
            "GRU",
            "Gather",
            "Gemm",
            "Identity",
            "If",
            "LayerNormalization",
            "Mul",
            "Pad",
            "Pow",
            "ReduceL2",
            "ReduceMean",
            "ReduceSum",
            "Relu",
            "Reshape",
            "STFT",
            "Shape",
            "Slice",
            "Sqrt",
            "Squeeze",
            "Transpose",
            "Unsqueeze",
        ],
        Layout::Expand => &["Expand"],
        _ => &["Identity"],
    };
    ExactImportedBackProfile {
        profile_identity: identity(layout).into(),
        implementation_identity: crate::hosted_model_infer::MODEL_INFER_IMPLEMENTATION.into(),
        adapter_artifact_identity: artifact(layout).into(),
        runtime: runtime.clone(),
        execution_profile: crate::hosted_model_infer::MODEL_INFER_PROFILE.into(),
        checkpoint: ImportedCheckpointIdentity::from_resource(model),
        minimum_ir: 9,
        maximum_ir: 9,
        opsets: vec![ImportedOpsetRange {
            domain: "".into(),
            minimum: opset,
            maximum: opset,
        }],
        operators: operators
            .iter()
            .map(|name| OnnxOperator {
                domain: String::new(),
                name: (*name).into(),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pair_requires_its_own_limits_and_refuses_accelerator_demand() {
        let pair = offer(Layout::Pair, 4096);
        let mut demand = requirement(Layout::Pair, 4096);
        assert_eq!(pair.admits(&demand), Ok(()));
        assert!(offer(Layout::Scalar, 4096).admits(&demand).is_err());
        assert!(pair.admits(&requirement(Layout::Scalar, 4096)).is_err());
        demand.compute_class = PortableComputeClass::Accelerator;
        assert_eq!(
            pair.admits(&demand),
            Err(ModelComputeRefusal::UnsupportedComputeClass)
        );
        assert_eq!(
            select_model_compute_offer(&[pair], &demand),
            Err(ModelComputeRefusal::ProviderUnavailable)
        );
    }
    #[test]
    fn native_offer_cannot_select_other_tensor_geometry_precision_or_unreserved_memory() {
        let offer = offer(Layout::Scalar, 4096);
        let exact = requirement(Layout::Scalar, 4096);
        assert_eq!(offer.admits(&exact), Ok(()));
        for case in 0..4 {
            let mut requested = exact.clone();
            match case {
                0 => requested.rank = 1,
                1 => requested.elements = vec![TensorElement::F64],
                2 => requested.working_memory_bytes = 4097,
                _ => requested.requires_checkpoint_write = true,
            }
            assert!(offer.admits(&requested).is_err());
        }
        assert!(offer.limits.cancellation_supported);
    }
}
