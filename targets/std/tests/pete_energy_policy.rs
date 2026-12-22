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
        ".reserve.measured <= .critical_permille",
        ".reserve.measured < .critical_permille",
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
        for (reserve, critical, low, expected) in [
            (Some(100), 100, 250, expected),
            (Some(99), 100, 250, "critical"),
            (Some(250), 100, 250, "low"),
            (Some(251), 100, 250, "nominal"),
            (Some(-1), 100, 250, "invalid_profile"),
            (Some(1001), 100, 250, "invalid_profile"),
            (None, 100, 250, "unknown"),
            (None, 251, 250, "invalid_profile"),
        ] {
            let input = [ExternalForeInput {
                front_port_id: "observation".into(),
                track: ConnectionTrack::Payload,
                bytes: threshold_input(&program, reserve, critical, low),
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
}

fn threshold_input(
    program: &PortableExpressionProgram,
    reserve: Option<i32>,
    critical: i32,
    low: i32,
) -> Vec<u8> {
    let StructuredInfoTypeShape::Record { fields, .. } = program.input_type.shape() else {
        panic!("threshold-policy record");
    };
    let fields = fields
        .iter()
        .map(|field| {
            let kind = field.value_type();
            let value = match field.name() {
                "reserve" => {
                    let StructuredInfoTypeShape::Variant { cases, .. } = kind.shape() else {
                        panic!("expected the checked reserve variant");
                    };
                    let tag = if reserve.is_some() {
                        "measured"
                    } else {
                        "absent"
                    };
                    let case = cases.iter().find(|case| case.tag() == tag).unwrap();
                    let payload = StructuredInfoValue::leaf(
                        case.payload_type().clone(),
                        reserve.map_or_else(Vec::new, |value| value.to_le_bytes().to_vec()),
                    )
                    .unwrap();
                    StructuredInfoValue::variant(kind.clone(), tag, payload).unwrap()
                }
                "critical_permille" => {
                    StructuredInfoValue::leaf(kind.clone(), critical.to_le_bytes().to_vec())
                        .unwrap()
                }
                "low_permille" => {
                    StructuredInfoValue::leaf(kind.clone(), low.to_le_bytes().to_vec()).unwrap()
                }
                other => panic!("unexpected policy field {other}"),
            };
            StructuredFieldValue::new(field.name(), value).unwrap()
        })
        .collect();
    StructuredInfoValue::record(program.input_type.clone(), fields)
        .unwrap()
        .canonical_bytes()
        .unwrap()
}
