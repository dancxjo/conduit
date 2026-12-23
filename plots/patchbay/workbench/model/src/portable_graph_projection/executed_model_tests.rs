//! One actual Std Play and the linear Patchbay projection of its exact Plan.
//! The reviewed CPU Back implements only this Add/Sub fixture. No ORT claim.
use conduit_ai::{
    fixed_tensor_resource::AdmittedFixedTensorResource,
    imported_model_descriptor::ImportedModelInspection,
    onnx_metadata::{
        external::{materialize, ExternalInitializer},
        OnnxMetadataRefusal,
    },
    onnx_tensor_io::ImportedOnnxTensorRefusal,
    ModelSignature, ModelTensorIoRefusal,
};
use conduit_core::{ConnectionTrack, ObservationKind, TerminalDisposition};
use conduit_data::{tensor_content_digest, NamedTensor, TensorBacking};
use conduit_face::FaceAspect;
use conduit_plot::rust_binding::{BoundedBytes, BoundedSequence, NativeRustBinding};
use conduit_std_host::ExternalForeInput;
use std::collections::BTreeMap;

#[path = "../../../../../../targets/std/tests/imported_model_infer/add_sub.rs"]
mod add_sub;
#[path = "../../../../../../semantics/ai/tests/common/admitted_tensor_fixture.rs"]
mod admitted;
#[path = "../../../../../../targets/std/tests/common_model_infer/mod.rs"]
mod common;
const SOURCE: &str =
    include_str!("../../../../../../targets/std/tests/fixtures/model-multi-linear.conduit");

// Independent SHA-256 pins for the protobuf with external y, the standalone
// graph with the same initializer, and the four little-endian bytes of 3.0.
const EXTERNAL: [u8; 32] = [
    34, 142, 16, 122, 212, 55, 177, 2, 229, 202, 2, 230, 78, 3, 90, 126, 47, 219, 227, 10, 29, 204,
    59, 49, 42, 204, 206, 132, 18, 128, 222, 132,
];
const INLINE: [u8; 32] = [
    47, 3, 199, 101, 245, 56, 26, 88, 111, 34, 34, 80, 92, 155, 117, 21, 48, 72, 179, 19, 181, 122,
    186, 112, 22, 69, 145, 128, 151, 112, 102, 205,
];
const WEIGHT: [u8; 32] = [
    234, 40, 69, 144, 11, 88, 86, 201, 191, 53, 75, 26, 169, 118, 27, 90, 166, 136, 142, 94, 214,
    23, 56, 254, 149, 121, 202, 66, 188, 15, 96, 84,
];

fn materialized(
    signature: ModelSignature,
    value: f32,
    inline: [u8; 32],
) -> Result<Vec<u8>, OnnxMetadataRefusal> {
    use add_sub::wire::{bytes, number};
    let location = [bytes(1, b"location"), bytes(2, b"y.bin")].concat();
    let initializer = bytes(
        5,
        &[
            number(1, 1),
            number(2, 1),
            bytes(8, b"y"),
            bytes(13, &location),
            number(14, 1),
        ]
        .concat(),
    );
    let source = add_sub::resource::resource(signature, add_sub::graph(false, &initializer));
    let raw = value.to_le_bytes();
    let tensor = admitted::tensor(&[1], &raw);
    let grant = admitted::access(&tensor);
    let weight =
        AdmittedFixedTensorResource::adopt(tensor.into(), raw.as_slice().into(), &grant).unwrap();
    materialize(
        &source,
        EXTERNAL,
        &[ExternalInitializer {
            name: "y",
            location: "y.bin",
            resource: &weight,
            sha256: WEIGHT,
        }],
        inline,
        1024,
    )
}

fn left() -> NamedTensor {
    let mut value = common::input([2., 0.]);
    let raw = 2f32.to_le_bytes();
    value.dimensions = BoundedSequence::try_from_iter([1]).unwrap();
    value.content_digest = tensor_content_digest(&raw);
    value.backing = TensorBacking::Inline(BoundedBytes::new(&raw).unwrap());
    NamedTensor {
        name: "left".into(),
        value,
    }
}

#[test]
fn external_default_runs_before_patchbay_inspects_the_same_plan() {
    let mut packet = None;
    let (mut host, plan, expanded) = common::host_plan_and_expansion(SOURCE, |signature| {
        // These failures precede construction of the provider and its Host.
        let mut wrong = INLINE;
        wrong[0] ^= 1;
        for (value, digest) in [(4., INLINE), (3., wrong)] {
            assert_eq!(
                materialized(signature.clone(), value, digest),
                Err(OnnxMetadataRefusal::DigestMismatch)
            );
        }
        let bytes = materialized(signature.clone(), 3., INLINE).unwrap();
        assert_eq!(bytes, add_sub::default_graph());
        let model = add_sub::bind(signature, bytes, INLINE, false);
        assert_eq!(
            model
                .prepare_inputs_with_defaults(vec![left()], 3)
                .unwrap_err(),
            ImportedOnnxTensorRefusal::Semantic(ModelTensorIoRefusal::ByteBound)
        );
        let inputs = model.prepare_inputs_with_defaults(vec![left()], 4).unwrap();
        packet = Some(inputs.encode().unwrap());
        Box::new(add_sub::prepare(model))
    });
    let mut outputs = common::Outputs::default();
    let report = host
        .run_external_plot_to(
            plan.fragments[0].clone(),
            &[ExternalForeInput {
                front_port_id: "inputs".into(),
                track: ConnectionTrack::Payload,
                bytes: packet.unwrap(),
            }],
            &mut outputs,
            &mut Vec::new(),
            &mut common::NoTimer,
        )
        .unwrap();
    assert!(matches!(
        report.observations.last().map(|o| &o.kind),
        Some(ObservationKind::PlanTerminal {
            disposition: TerminalDisposition::Completed
        })
    ));
    assert_eq!(report.kernel.unwrap().active_play.plan_id, plan.plan_id);
    assert_eq!(outputs.0.len(), 1);
    let values = outputs.0[0]
        .get()
        .iter()
        .map(|item| {
            let TensorBacking::Inline(raw) = &item.value.backing else {
                panic!("inline result")
            };
            (
                item.name.as_str(),
                f32::from_le_bytes(raw.as_slice().try_into().unwrap()),
            )
        })
        .collect::<BTreeMap<_, _>>();
    assert_eq!(values, BTreeMap::from([("upper", 5.), ("lower", -1.)]));
    let selected =
        ImportedModelInspection::from_planned_gear(&plan.fragments[0].placements[0]).unwrap();
    assert_eq!(selected.checkpoint.graph, INLINE);
    let (face, nav, cursor) =
        super::super::super::plan_test_support::focused_gear(&expanded, &plan, FaceAspect::Plan);
    assert_eq!(face.basis.plan_id.as_ref(), Some(&plan.plan_id));
    let lines =
        conduit_face::render_linear_navigation(&face, &nav.navigation, &nav.projection, &cursor)
            .unwrap()
            .lines;
    for (key, digest) in [
        ("inference-graph-id", INLINE),
        ("inference-admission-id", selected.admission_identity),
        ("inference-sidecar-id", selected.checkpoint.sidecar),
        ("inference-signature-id", selected.checkpoint.signature),
        ("inference-descriptor-id", selected.checkpoint.descriptor),
    ] {
        let hex = digest
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        assert!(
            lines.iter().any(|l| l.contains(key) && l.contains(&hex)),
            "{key}"
        );
    }
    for (key, port, graph) in [
        ("inference-input", "left", "x"),
        ("inference-input", "right", "y"),
        ("inference-output", "upper", "sum"),
        ("inference-output", "lower", "difference"),
    ] {
        let binding = format!("port={port:?} graph={graph:?}");
        let row = face
            .properties
            .iter()
            .find_map(|p| match &p.value {
                conduit_face::FacePropertyValue::Text(t)
                    if p.name == key && t.contains(&binding) =>
                {
                    Some(t)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing {binding}"));
        assert!(row.contains("max=4 bytes"));
        let quoted = format!("{row:?}");
        assert!(
            lines
                .iter()
                .any(|line| line.contains(key) && line.contains(&quoted)),
            "{binding}"
        );
    }
}
