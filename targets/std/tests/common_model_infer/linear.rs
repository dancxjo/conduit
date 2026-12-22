//! Immutable linear-model fixtures shared by local and member execution.
use conduit_ai::*;
use conduit_core::*;
use conduit_data::{
    tensor_content_digest, NamedTensor, NamedTensorBundle, TensorAxis, TensorAxisRole,
    TensorBacking, TensorElement, TensorValue,
};
use conduit_plot::rust_binding::{BoundedBytes, BoundedSequence};
use std::sync::Arc;
pub fn offer() -> ModelComputeOffer {
    ModelComputeOffer {
        identity: "std/linear-f32".into(),
        supported_operations: vec![ModelComputeOperation::Inference],
        accepted_formats: vec!["model/reference-linear".into()],
        supported_elements: vec![TensorElement::F32],
        solver_profiles: vec![],
        determinism_profiles: vec!["deterministic/f32".into()],
        checkpoint_loading: false,
        checkpoint_writing: false,
        limits: ModelComputeLimits {
            maximum_model_bytes: 1024,
            maximum_working_memory_bytes: 1024,
            maximum_device_memory_bytes: 0,
            maximum_input_bytes: 8,
            maximum_output_bytes: 8,
            maximum_batch_items: 1,
            maximum_rank: 1,
            maximum_in_flight: 1,
            maximum_queue_items: 1,
            maximum_queue_bytes: 8,
            cancellation_supported: true,
            compute: ComputeCapacity {
                class: PortableComputeClass::GeneralCpu,
                minimum_lanes: 1,
                preferred_lanes: 1,
                maximum_lanes: 1,
                service: ComputeServiceGuarantee::Shared,
            },
        },
        cache_policy: ModelCachePolicy::bounded(1024, 1).unwrap(),
    }
}

pub fn runtime(adapter: &str) -> ModelComputeRuntimeIdentity {
    ModelComputeRuntimeIdentity {
        provider_name: "conduit-std".into(),
        runtime_name: "native-rust".into(),
        runtime_version: "1".into(),
        runtime_build_identity: format!("build/{adapter}/1"),
        adapter_artifact_identity: format!("adapter/{adapter}/1"),
        device_evidence: "observed/cpu".into(),
        precision_profile: "f32".into(),
    }
}

pub fn input(values: [f32; 2]) -> TensorValue {
    let bytes = values
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect::<Vec<_>>();
    TensorValue {
        element: TensorElement::F32,
        dimensions: BoundedSequence::try_from_iter([2]).unwrap(),
        axes: BoundedSequence::try_from_iter([TensorAxis {
            role: TensorAxisRole::Feature,
            identity: Some("linear-feature".into()),
            unit: None,
        }])
        .unwrap(),
        content_digest: tensor_content_digest(&bytes),
        backing: TensorBacking::Inline(BoundedBytes::new(&bytes).unwrap()),
    }
}

pub fn bundle(value: TensorValue) -> NamedTensorBundle {
    NamedTensorBundle::from_values(vec![NamedTensor {
        name: "input".into(),
        value,
    }])
    .unwrap()
}

pub fn model(signature: ModelSignature) -> AdmittedModelResource {
    let bytes: Arc<[u8]> = Arc::from(
        [2_f32, 0., 0., -1., 1., 4.]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect::<Vec<_>>(),
    );
    let reference = BoundedResourceRef {
        identity: ResourceSemanticIdentity::from_digest(model_content_digest(&bytes)),
        content_profile: "model/reference-linear".into(),
        access_class: "test/immutable-linear".into(),
        extent: ResourceExtent {
            bytes: 24,
            items: None,
        },
        lifetime: ResourceLifetime {
            version: ResourceVersionIdentity::from_digest([7; 32]),
            expires_at: None,
        },
    };
    let binding = ResourceReferenceBinding {
        identity: reference.identity,
        version: reference.lifetime.version,
        content_profile: reference.content_profile.clone(),
        access_class: reference.access_class.clone(),
        handle: "test/local-linear".into(),
        authority_contract: MODEL_READ_AUTHORITY.into(),
        authority_grant: "test/linear-read".into(),
        maximum_bytes: 24,
        maximum_items: None,
        availability: ResourceReferenceAvailability::Available,
    };
    let artifact = ModelArtifact {
        architecture_profile: "reference/affine-2x2@1".into(),
        format_profile: "model/reference-linear".into(),
        precision_profile: "f32".into(),
        state_schema_version: 1,
        signature_identity: signature.semantic_digest().unwrap(),
        content: reference,
    };
    AdmittedModelResource::adopt(artifact, signature, bytes, &binding).unwrap()
}
pub fn requirement() -> ModelComputeRequirement {
    ModelComputeRequirement {
        operation: ModelComputeOperation::Inference,
        model_format: "model/reference-linear".into(),
        elements: vec![TensorElement::F32],
        rank: 1,
        model_bytes: 24,
        working_memory_bytes: 64,
        device_memory_bytes: 0,
        input_bytes: 8,
        output_bytes: 8,
        batch_items: 1,
        compute_class: PortableComputeClass::GeneralCpu,
        minimum_lanes: 1,
        preferred_lanes: 1,
        maximum_lanes: 1,
        minimum_service: ComputeServiceGuarantee::Shared,
        solver_profile: None,
        determinism_profile: "deterministic/f32".into(),
        requires_checkpoint_load: false,
        requires_checkpoint_write: false,
    }
}
