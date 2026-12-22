use conduit_ai::{imported_onnx::*, *};
use conduit_core::*;
use std::sync::Arc;
pub fn imported(signature: ModelSignature) -> ImportedOnnxResource {
    let path = std::env::var("CONDUIT_TEST_WINDOW_GRAPH").unwrap();
    use std::io::Read;
    const SIZE: usize = 3_273_561;
    let mut bytes = Vec::with_capacity(SIZE + 1);
    std::fs::File::open(path)
        .unwrap()
        .take((SIZE + 1) as u64)
        .read_to_end(&mut bytes)
        .unwrap();
    assert_eq!(bytes.len(), SIZE);
    let bytes: Arc<[u8]> = bytes.into();
    let binding = |a: &str, b: &str| ImportedPortBinding {
        semantic_port: a.into(),
        graph_name: b.into(),
    };
    let sidecar = OnnxSidecar {
        graph_sha256: [
            64, 38, 194, 95, 50, 137, 70, 87, 129, 18, 54, 89, 232, 1, 60, 83, 225, 222, 29, 106,
            151, 186, 65, 199, 18, 230, 136, 72, 118, 140, 113, 14,
        ],
        graph_name: "main_graph".into(),
        signature_identity: signature.semantic_digest().unwrap(),
        inputs: vec![binding("window", "audio")],
        outputs: vec![binding("features", "se")],
    };
    let reference = BoundedResourceRef {
        identity: ResourceSemanticIdentity::from_digest(model_content_digest(&bytes)),
        content_profile: ONNX_FORMAT_PROFILE.into(),
        access_class: "proof/native-immutable-model".into(),
        extent: ResourceExtent {
            bytes: bytes.len() as u64,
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
        handle: "proof/native-model".into(),
        authority_contract: MODEL_READ_AUTHORITY.into(),
        authority_grant: "proof/immutable-model-read".into(),
        maximum_bytes: reference.extent.bytes,
        maximum_items: None,
        availability: ResourceReferenceAvailability::Available,
    };
    let artifact = ModelArtifact {
        architecture_profile: "model/window-embedding@1".into(),
        format_profile: ONNX_FORMAT_PROFILE.into(),
        precision_profile: "tensor/f32@1".into(),
        state_schema_version: 1,
        signature_identity: signature.semantic_digest().unwrap(),
        content: reference,
    };
    let resource = AdmittedModelResource::adopt(artifact, signature, bytes, &binding).unwrap();

    ImportedOnnxResource::bind_with_branches(resource, &sidecar).unwrap()
}

#[allow(dead_code)] // Used by the direct sealed-worker control only.
pub fn synthetic_window(seed: i32) -> Vec<u8> {
    (0..16000)
        .flat_map(|i| (((i * seed) as f32 * 0.043).sin() * 0.03).to_le_bytes())
        .collect()
}
