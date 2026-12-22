//! Explicit real checkpoint test with synthetic inputs only.
#![cfg(all(
    feature = "native-model-backing",
    target_os = "linux",
    target_arch = "x86_64",
    target_env = "gnu"
))]
#[path = "native_model_infer/allocation.rs"]
mod allocation;
#[path = "common_model_infer/mod.rs"]
mod common;
#[path = "native_model_infer/fixture.rs"]
#[allow(dead_code)]
mod fixture;
use conduit_ai::{imported_onnx::*, *};
use conduit_core::*;
use conduit_data::*;
use conduit_plot::rust_binding::{BoundedBytes, BoundedSequence, NativeRustBinding};
use conduit_std_host::{hosted_native_model::prepare_native_model, ExternalForeInput};
use std::sync::Arc;
fn imported(signature: ModelSignature) -> ImportedOnnxResource {
    let path = std::env::var("CONDUIT_TEST_WINDOW_GRAPH").unwrap();
    let bytes: Arc<[u8]> = std::fs::read(path).unwrap().into();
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
#[test]
#[ignore = "requires explicit pinned graph and installed ORT"]
fn window_through_ordinary_play() {
    let (mut host, plan) = common::host_plan(
        include_str!("fixtures/model-window-f32.conduit"),
        |signature| {
            let model = imported(signature);
            Box::new(
                prepare_native_model(
                    model,
                    fixture::worker(),
                    fixture::profile(),
                    fixture::grant(),
                )
                .unwrap(),
            )
        },
    );
    let mut prior = None;
    for seed in [1, 2, 1] {
        let samples: Vec<u8> = (0..16000)
            .flat_map(|i| (((i * seed) as f32 * 0.043).sin() * 0.03).to_le_bytes())
            .collect();
        let input = NamedTensorBundle::from_values(vec![NamedTensor {
            name: "window".into(),
            value: TensorValue {
                element: TensorElement::F32,
                dimensions: BoundedSequence::try_from_iter([16000, 1]).unwrap(),
                axes: BoundedSequence::try_from_iter(
                    [TensorAxisRole::Time, TensorAxisRole::Channel].map(|role| TensorAxis {
                        role,
                        identity: None,
                        unit: None,
                    }),
                )
                .unwrap(),
                content_digest: tensor_content_digest(&samples),
                backing: TensorBacking::Inline(BoundedBytes::new(&samples).unwrap()),
            },
        }])
        .unwrap();
        let inputs = [ExternalForeInput {
            front_port_id: "inputs".into(),
            track: ConnectionTrack::Payload,
            bytes: input.encode().unwrap(),
        }];
        let mut sink = allocation::Sink::new();
        let mut probe = allocation::Probe::default();
        let mut events = Vec::new();
        let result = host.run_external_plot_to(
            plan.fragments[0].clone(),
            &inputs,
            &mut sink,
            &mut events,
            &mut probe,
        );
        allocation::stop();
        let report = result.unwrap();
        assert!(matches!(
            report.observations.last().map(|v| &v.kind),
            Some(ObservationKind::PlanTerminal {
                disposition: TerminalDisposition::Completed
            })
        ));
        assert_eq!(
            (probe.phases, probe.calls, probe.bytes, sink.calls),
            (2, 0, 0, 1)
        );
        let output = NamedTensorBundle::decode(&sink.bytes[..sink.length]).unwrap();
        assert_eq!(output.get().len(), 1);
        let item = &output.get()[0];
        assert_eq!(item.name, "features");
        assert_eq!(item.value.dimensions.as_slice(), [1, 256]);
        let TensorBacking::Inline(raw) = &item.value.backing else {
            panic!()
        };
        assert_eq!(raw.as_slice().len(), 1024);
        assert!(raw
            .as_slice()
            .chunks_exact(4)
            .all(|v| f32::from_le_bytes(v.try_into().unwrap()).is_finite()));
        if let Some(ref first) = prior {
            assert_eq!(first == &output, seed == 1);
        } else {
            prior = Some(output);
        }
    }
}
