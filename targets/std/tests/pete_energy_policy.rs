//! Exercise a source-owned Pete policy through both existing expression Backs.

#[path = "replan_common/expression.rs"]
#[allow(dead_code)]
mod fixture;

use conduit_core::{
    ConnectionTrack, OfferGeneration, StructuredFieldValue, StructuredInfoTypeShape,
    StructuredInfoValue, StructuredInfoValueShape,
};
use conduit_plot::PortableExpressionProgram;
use conduit_std_host::{ExternalForeInput, StdHostConfig};

const SOURCE: &str = include_str!("../../../bodies/pete/plots/energy-classification.conduit");

#[test]
fn pete_policy_source_changes_behavior_on_both_installed_expression_backs() {
    let revised = SOURCE.replace(
        ".reserve_permille <= .critical_permille",
        ".reserve_permille < .critical_permille",
    );
    let mut checked_id = None;
    for (source, expected) in [(SOURCE, "critical"), (revised.as_str(), "low")] {
        let (mut case, program) = fixture::case_for_source(
            StdHostConfig {
                host_id: "host/pete-energy-policy-proof".into(),
                boot_id: "boot/pete-energy-policy-proof".into(),
                offer_generation: OfferGeneration(1),
            },
            source,
            "pete/classify-energy",
            true,
        );
        if let Some(previous) = checked_id.replace(case.previous.checked_plot_id.clone()) {
            assert_ne!(previous, case.previous.checked_plot_id);
        }
        assert_eq!(
            case.previous.checked_plot_id,
            case.candidate.checked_plot_id
        );
        assert_ne!(
            case.previous.fragments[0].placements[0].implementation_id,
            case.candidate.fragments[0].placements[0].implementation_id,
        );
        let input = [ExternalForeInput {
            front_port_id: "observation".into(),
            track: ConnectionTrack::Payload,
            bytes: threshold_input(&program),
        }];
        for fragment in [&case.previous.fragments[0], &case.candidate.fragments[0]] {
            let mut outputs = fixture::Outputs::default();
            case.host
                .run_external_plot_to(
                    fragment.clone(),
                    &input,
                    &mut outputs,
                    &mut std::io::sink(),
                    &mut fixture::NoTimer,
                )
                .unwrap();
            let [delivery] = outputs.0.as_slice() else {
                panic!("one committed energy classification");
            };
            let value = StructuredInfoValue::from_canonical_bytes(&delivery.bytes).unwrap();
            let StructuredInfoValueShape::Variant { tag, .. } = value.shape() else {
                panic!("bounded energy classification");
            };
            assert_eq!(tag, expected);
        }
    }
}

fn threshold_input(program: &PortableExpressionProgram) -> Vec<u8> {
    let StructuredInfoTypeShape::Record { fields, .. } = program.input_type.shape() else {
        panic!("threshold-policy record");
    };
    let fields = fields
        .iter()
        .map(|field| {
            let value: i32 = match field.name() {
                "reserve_permille" | "critical_permille" => 100,
                "low_permille" => 250,
                other => panic!("unexpected policy field {other}"),
            };
            StructuredFieldValue::new(
                field.name(),
                StructuredInfoValue::leaf(field.value_type().clone(), value.to_le_bytes().to_vec())
                    .unwrap(),
            )
            .unwrap()
        })
        .collect();
    StructuredInfoValue::record(program.input_type.clone(), fields)
        .unwrap()
        .canonical_bytes()
        .unwrap()
}
