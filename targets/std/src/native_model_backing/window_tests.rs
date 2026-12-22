//! Explicit synthetic test only. No microphone or enrollment data.
use super::*;
use conduit_ai::{imported_onnx::*, *};
use conduit_core::*;
use conduit_data::{TensorAxisRole as A, TensorElement};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
#[test]
#[ignore = "requires externally supplied pinned graph, native worker and runtime"]
fn selected_window_runs_in_the_sealed_worker() -> Result<(), NativeBackingRefusal> {
    let path = std::env::var("CONDUIT_TEST_WINDOW_GRAPH").unwrap();
    let bytes: Arc<[u8]> = std::fs::read(path).unwrap().into();
    assert_eq!(Layout::identify(&bytes)?, Layout::Window);
    let port = |name: &str, axes: Vec<(u64, A)>, bytes| {
        ModelPortConstraint::from_parts(
            name.into(),
            "data/tensor@1".into(),
            ModelPortPresence::Required,
            ModelValueConstraint::tensor(
                ModelTensorConstraint::from_parts(
                    vec![TensorElement::F32],
                    axes.into_iter()
                        .map(|(n, a)| {
                            ModelAxisConstraint::new(ModelDimensionConstraint::fixed(n).unwrap(), a)
                                .unwrap()
                        })
                        .collect(),
                    bytes,
                    ModelTensorNumericPolicy::FiniteOnly,
                )
                .unwrap(),
            )
            .unwrap(),
        )
        .unwrap()
    };
    let signature = ModelSignature::from_parts(
        "test/audio-vector@1".into(),
        1,
        vec![ModelOperation::Infer],
        vec![port(
            "window",
            vec![(16000, A::Time), (1, A::Channel)],
            64000,
        )],
        vec![port(
            "features",
            vec![(1, A::Batch), (256, A::Feature)],
            1024,
        )],
    )
    .unwrap();
    let binding = |a: &str, b: &str| ImportedPortBinding {
        semantic_port: a.into(),
        graph_name: b.into(),
    };
    let sidecar = OnnxSidecar {
        graph_sha256: super::Layout::Window.graph_digest(),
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
    let resource = AdmittedModelResource::adopt(artifact, signature, bytes, &binding)
        .map_err(|_| NativeBackingRefusal::IdentityMismatch)?;
    let library = std::env::var("CONDUIT_ORT_LIBRARY")
        .map_err(|_| NativeBackingRefusal::UnsupportedProfile)?;
    let profile = NativeCpuProfile {
        runtime_library: library,
        runtime_sha256: super::profile::RUNTIME_SHA256,
        maximum_calls: 1024,
    };
    let grant = NativeBackingGrant {
        maximum_private_bytes: 64 * 1024 * 1024,
        maximum_fixed_mapping_bytes: 256 * 1024 * 1024,
    };

    let executable = std::env::var("CONDUIT_TEST_WINDOW_WORKER").unwrap();
    let model = ImportedOnnxResource::bind_with_branches(resource, &sidecar).unwrap();
    let mut native = PreparedNativeModel::prepare(
        std::path::Path::new(&executable),
        profile,
        grant,
        Arc::new(model),
    )?;
    let mut prior = None;
    for seed in [1, 2, 1] {
        let bytes: Vec<u8> = (0..16000)
            .flat_map(|i| (((i * seed) as f32 * 0.043).sin() * 0.03).to_le_bytes())
            .collect();
        let start = Instant::now();
        let id = native.begin_values(&[&bytes])?;
        let output = loop {
            assert!(start.elapsed() < Duration::from_secs(10));
            if native.poll_f32(id)? {
                if let Some(output) = native.take_values(id, |v| v.to_vec())? {
                    break output;
                }
            }
            std::thread::yield_now();
        };
        eprintln!(
            "sealed window bytes={} elapsed={:?}",
            output.len(),
            start.elapsed()
        );
        assert!(Layout::Window.valid_output(&output));
        if let Some(ref first) = prior {
            assert_eq!(first == &output, seed == 1);
        } else {
            prior = Some(output);
        }
        native.verify_backing()?;
    }
    native.unload()
}
