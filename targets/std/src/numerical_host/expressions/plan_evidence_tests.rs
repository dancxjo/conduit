use super::{
    tests::{authored, source},
    StdHost,
};
use conduit_core::{
    BaseImplementationId, ConnectionTrack, PortDirection, StructuredInfoValue,
    StructuredInfoValueShape, MAXIMUM_STRUCTURED_CANONICAL_BYTES,
};
use std::collections::BTreeMap;

#[test]
fn the_selected_plan_retains_why_the_reference_profile_was_offered() {
    let text = source(". == 1 ? \"yes\" : \"no\"").replace("result: U64", "result: Text");
    let authored = authored(&text);
    let mut host = StdHost::new();
    host.prepare_expression_realizations(&authored.expanded)
        .unwrap();
    let offer = host
        .advertisement()
        .capabilities
        .iter()
        .find(|offer| super::owns(offer))
        .unwrap();
    assert_eq!(
        offer.implementation.implementation_id.as_str(),
        conduit_std_offers::PURE_EXPRESSION_STD_IMPLEMENTATION
    );
    let evidence = StructuredInfoValue::from_canonical_bytes(
        offer.realization_properties[0].canonical_value(),
    )
    .unwrap();
    let StructuredInfoValueShape::Record(fields) = evidence.shape() else {
        panic!()
    };
    assert_eq!(fields[0].name(), "tape-profile-refusal");
    let StructuredInfoValueShape::Leaf(bytes) = fields[0].value().shape() else {
        panic!()
    };
    assert!(std::str::from_utf8(bytes)
        .unwrap()
        .contains("scalar-tape/fixed-integer-bool@1"));
    let plan = planned(&authored, &host);
    assert!(
        plan.fragments[0].placements[0].realization_properties == offer.realization_properties,
        "the selected Plan dropped eligibility evidence"
    );
}

#[test]
fn unrelated_source_keeps_the_advertisement_unchanged() {
    let mut host = StdHost::new();
    let before = host.advertisement().clone();
    host.prepare_expression_realizations(&authored("plot arithmetic {\n}\n").expanded)
        .unwrap();
    assert!(
        host.advertisement() == &before,
        "unrelated Source changed the Host"
    );
}

#[test]
fn an_unused_native_record_input_is_not_automatically_advertised() {
    let plot = authored("type Small = U64 in 0..=10\ntype Envelope = {\n value: Small\n}\nplot arithmetic (\n >> value: Envelope\n result: U64 >>\n) = (7)\n");
    let mut host = StdHost::new();
    let before = host.advertisement().clone();
    let why = host
        .prepare_expression_realizations(&plot.expanded)
        .unwrap_err();
    assert!(why.contains("native-law-witness-unavailable"), "{why}");
    assert!(
        host.advertisement() == &before,
        "unsupported field laws changed the Host"
    );
}

#[test]
fn unused_record_laws_cannot_disappear_at_either_automatic_profile() {
    for (result, body) in [("U64", "7"), ("Text", "\"ok\"")] {
        let source = format!("type Ordered = {{\n low: U64\n high: U64\n where .low <= .high\n}}\ntype Envelope = {{\n pair: Ordered\n}}\nplot arithmetic (\n >> value: Envelope\n result: {result} >>\n) = ({body})\n");
        let plain = authored(&source.replace(" where .low <= .high\n", ""));
        let mut host = StdHost::new();
        host.prepare_expression_realizations(&plain.expanded)
            .unwrap();
        let before = host.advertisement().clone();
        let constrained = authored(&source);
        let refusal = host
            .prepare_expression_realizations(&constrained.expanded)
            .unwrap_err();
        assert!(
            refusal.contains("native-law-witness-unavailable"),
            "{refusal}"
        );
        assert_eq!(host.advertisement(), &before);
    }
}

fn planned(authored: &conduit_plot::ExpandedAuthoringPlot, host: &StdHost) -> conduit_core::Plan {
    let hosts = [host.advertisement().clone()];
    let placements =
        conduit_planner::default_expanded_placements(&authored.expanded, &hosts).unwrap();
    let boundaries = [
        (PortDirection::Input, "value"),
        (PortDirection::Output, "result"),
    ]
    .into_iter()
    .map(|(direction, name)| {
        (
            conduit_planner::ForeBoundaryKey {
                direction,
                front_port_id: name.into(),
                track: ConnectionTrack::Payload,
            },
            conduit_planner::ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: MAXIMUM_STRUCTURED_CANONICAL_BYTES as u32,
            },
        )
    })
    .collect();
    let plan = conduit_planner::plan_expanded_authoring_with_options(
        authored,
        &hosts,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        conduit_planner::PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: MAXIMUM_STRUCTURED_CANONICAL_BYTES as u32,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundaries,
    )
    .unwrap();
    assert!(conduit_core::verify_plan(&plan));
    plan
}

#[test]
fn checked_results_reach_the_installed_host_with_lazy_integer_arithmetic() {
    play_checked("plot arithmetic (\n >> value: U64\n result: U64? >>\n) {\n value >> (some(. < 100 ? . + 1 : 100 / .)) >> result\n}\n");
    let cases = [
        (
            "type Answer = {\n number: U64\n}\n",
            "Answer",
            "{ number: . < 100 ? . + 1 : 100 / . }",
        ),
        (
            "type Choice =\n small U64\n | large U64\n",
            "Choice",
            ". < 100 ? Choice.small(. + 1) : Choice.large(100 / .)",
        ),
    ];
    for (declaration, result, body) in cases {
        play_checked(&format!(
            "{declaration}plot arithmetic (\n >> value: U64\n result: {result} >>\n) = ({body})\n"
        ));
    }
}

fn play_checked(source: &str) {
    use crate::host_execution::scalar_tape_fixture::{NoTimer, Outputs};
    use conduit_core::ConfigurationValue;
    use conduit_plot::PortableExpressionProgram;
    let authored = authored(source);
    let mut host = StdHost::new();
    host.prepare_expression_realizations(&authored.expanded)
        .unwrap();
    let before = host.advertisement().clone();
    host.prepare_expression_realizations(&authored.expanded)
        .unwrap();
    assert_eq!(host.advertisement(), &before);
    let plan = planned(&authored, &host);
    let placement = &plan.fragments[0].placements[0];
    assert_eq!(
        placement.execution_profile_id.as_str(),
        super::CHECKED_PROFILE
    );
    assert_eq!(
        placement.configuration,
        authored.expanded.gears[0].configuration
    );
    let ConfigurationValue::Text(encoded) = &placement.configuration[0].value else {
        panic!()
    };
    let program = PortableExpressionProgram::from_canonical_hex(encoded).unwrap();
    for value in [0u64, 41, 100, u64::MAX] {
        let input = value.to_le_bytes();
        let mut output = Outputs::default();
        let report = host
            .run_external_plot_to(
                plan.fragments[0].clone(),
                &[crate::ExternalForeInput {
                    front_port_id: "value".into(),
                    track: ConnectionTrack::Payload,
                    bytes: input.to_vec(),
                }],
                &mut output,
                &mut Vec::new(),
                &mut NoTimer,
            )
            .unwrap();
        assert_eq!(output.0, [program.evaluate(&input).unwrap()]);
        let kernel = report.kernel.unwrap();
        assert!(kernel
            .kernel_sign
            .iter()
            .any(|e| e.kind == conduit_kernel::KernelEventKind::HostCallCompleted));
    }
}

#[test]
fn unordered_record_fields_retain_their_exact_declaration_identity() {
    let source = "type Three = {\n z: U64\n a: U64\n b: U64\n}\nplot arithmetic (\n >> value: Three\n result: U64 >>\n) = (.z)\n";
    let mut host = StdHost::new();
    host.prepare_expression_realizations(&authored(source).expanded)
        .unwrap();
    let before = host.advertisement().clone();
    let guarded = source.replace(" b: U64", " b: U64\n where .z <= .a");
    assert!(host
        .prepare_expression_realizations(&authored(&guarded).expanded)
        .unwrap_err()
        .contains("native-law-witness-unavailable"));
    assert_eq!(host.advertisement(), &before);
}
