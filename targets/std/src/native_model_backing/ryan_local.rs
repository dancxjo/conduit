//! Adopt the qualified local Ryan checkpoint without a synthesis executable.
use super::profile::{RYAN_IMAGE, RYAN_PROFILE};
use conduit_ai::{
    imported_onnx::{
        ImportedOnnxResource, ImportedPortBinding, OnnxSidecar, INLINE_ONNX_FORMAT_PROFILE,
    },
    onnx_metadata::{inspect_inline_onnx, OnnxDimension, OnnxPort},
    *,
};
use conduit_core::*;
use conduit_data::TensorAxisRole;
use std::{fs::File, io::Read, path::Path, sync::Arc};

pub(super) fn load_checkpoint(path: &Path) -> Result<ImportedOnnxResource, String> {
    let mut graph = Vec::new();
    File::open(path)
        .and_then(|file| {
            file.take(RYAN_IMAGE.bytes as u64 + 1)
                .read_to_end(&mut graph)
        })
        .map_err(|error| format!("read qualified Ryan checkpoint: {error}"))?;
    RYAN_IMAGE
        .verify(&graph)
        .map_err(|error| format!("qualified Ryan checkpoint: {error:?}"))?;
    let metadata = inspect_inline_onnx(&graph, RYAN_IMAGE.sha256)
        .map_err(|error| format!("qualified Ryan model ports: {error:?}"))?;
    let [tokens, length, scales] = metadata.inputs.as_slice() else {
        return Err("qualified Ryan checkpoint has a different input count".into());
    };
    let [waveform] = metadata.outputs.as_slice() else {
        return Err("qualified Ryan checkpoint has a different output count".into());
    };
    let signature = ModelSignature::from_parts(
        RYAN_PROFILE.into(),
        1,
        vec![ModelOperation::Infer],
        vec![
            port("phoneme-ids", tokens)?,
            port("phoneme-count", length)?,
            port("voice-scales", scales)?,
        ],
        vec![port("waveform", waveform)?],
    )
    .map_err(|error| format!("qualified Ryan signature: {error:?}"))?;
    let signature_identity = signature
        .semantic_digest()
        .map_err(|error| format!("Ryan signature digest: {error:?}"))?;
    let bind = |semantic: &str, port: &OnnxPort| ImportedPortBinding {
        semantic_port: semantic.into(),
        graph_name: port.name.clone(),
    };
    let sidecar = OnnxSidecar {
        graph_sha256: RYAN_IMAGE.sha256,
        graph_name: metadata.graph_name,
        signature_identity: signature_identity.clone(),
        inputs: vec![
            bind("phoneme-ids", tokens),
            bind("phoneme-count", length),
            bind("voice-scales", scales),
        ],
        outputs: vec![bind("waveform", waveform)],
    };
    let content_digest = model_content_digest(&graph);
    let content = BoundedResourceRef {
        identity: ResourceSemanticIdentity::from_digest(content_digest),
        content_profile: INLINE_ONNX_FORMAT_PROFILE.into(),
        access_class: "std/qualified-ryan-checkpoint".into(),
        extent: ResourceExtent {
            bytes: graph.len() as u64,
            items: None,
        },
        lifetime: ResourceLifetime {
            version: ResourceVersionIdentity::from_digest(content_digest),
            expires_at: None,
        },
    };
    let binding = ResourceReferenceBinding {
        identity: content.identity,
        version: content.lifetime.version,
        content_profile: content.content_profile.clone(),
        access_class: content.access_class.clone(),
        handle: "std/qualified-ryan-checkpoint".into(),
        authority_contract: MODEL_READ_AUTHORITY.into(),
        authority_grant: "grant/local-qualified-ryan-checkpoint".into(),
        maximum_bytes: content.extent.bytes,
        maximum_items: None,
        availability: ResourceReferenceAvailability::Available,
    };
    let artifact = ModelArtifact {
        architecture_profile: RYAN_PROFILE.into(),
        format_profile: INLINE_ONNX_FORMAT_PROFILE.into(),
        precision_profile: "std/ryan-i64-f32@1".into(),
        state_schema_version: 1,
        signature_identity,
        content,
    };
    let graph: Arc<[u8]> = graph.into();
    let resource = AdmittedModelResource::adopt(artifact, signature, graph, &binding)
        .map_err(|error| format!("adopt qualified Ryan checkpoint: {error:?}"))?;
    ImportedOnnxResource::bind(resource, &sidecar)
        .map_err(|error| format!("bind qualified Ryan checkpoint: {error:?}"))
}

fn port(identity: &str, port: &OnnxPort) -> Result<ModelPortConstraint, String> {
    let axes = port
        .dimensions
        .iter()
        .map(|dimension| {
            let dimension = match dimension {
                OnnxDimension::Fixed(size) => ModelDimensionConstraint::fixed(*size),
                OnnxDimension::Symbol(name) if name == "batch_size" || name == "time" => {
                    ModelDimensionConstraint::fixed(1)
                }
                OnnxDimension::Symbol(name) if name == "phonemes" => {
                    ModelDimensionConstraint::bounded(256, 1)
                }
                OnnxDimension::Symbol(name) if name == "Unsqueezeoutput_dim_3" => {
                    ModelDimensionConstraint::bounded(88_200, 1)
                }
                _ => return Err("unexpected axis in the qualified Ryan checkpoint".into()),
            }
            .map_err(|error| format!("Ryan axis bound: {error:?}"))?;
            ModelAxisConstraint::new(dimension, TensorAxisRole::Feature)
                .map_err(|error| format!("Ryan axis: {error:?}"))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let tensor = ModelTensorConstraint::from_parts(
        vec![port.element],
        axes,
        352_800,
        ModelTensorNumericPolicy::Ieee,
    )
    .map_err(|error| format!("Ryan tensor profile: {error:?}"))?;
    ModelPortConstraint::from_parts(
        identity.into(),
        "data/tensor@1".into(),
        ModelPortPresence::Required,
        ModelValueConstraint::tensor(tensor)
            .map_err(|error| format!("Ryan tensor value: {error:?}"))?,
    )
    .map_err(|error| format!("Ryan port: {error:?}"))
}
