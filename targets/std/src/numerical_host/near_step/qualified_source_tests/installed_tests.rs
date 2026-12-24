use super::*;
use crate::host_execution::scalar_tape_fixture::{NoTimer, Outputs};
use crate::numerical_host::qualified;
use crate::{ExternalForeInput, StdHost};
use std::collections::BTreeMap;
fn authored(limit: &str, profile_enabled: bool) -> ExpandedAuthoringPlot {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    conduit_semantic_catalog::install_numerical_catalogs(&mut startup, &mut profile).unwrap();
    if profile_enabled {
        startup
            .install_qualified_arithmetic_output(
                conduit_semantic_catalog::qualified_near_quantity_type(),
            )
            .unwrap();
    }
    let bound = if profile_enabled { " <= 32768B" } else { "" };
    let source=format!("plot fold (\n >> value: Frequency near 0.001Hz\n result: Frequency near {limit}{bound} >>\n) = ((. + 10000000000000000Hz) - 10000000000000000Hz)\n");
    let checked = check_syntax_document(&parse_syntax_document(&source), &startup).unwrap();
    expand_canonical_plot_for_authoring(&checked, "fold", &profile).unwrap()
}
fn planned(limit: &str) -> (StdHost, Plan, PortableExpressionProgram) {
    let authored = authored(limit, true);
    let gear = &authored.expanded.gears[0];
    let ConfigurationValue::Text(encoded) = &gear.configuration[0].value else {
        panic!()
    };
    let program = PortableExpressionProgram::from_canonical_hex(encoded).unwrap();
    assert_eq!(
        program.input_type,
        conduit_semantic_catalog::near_quantity_type()
    );
    assert_eq!(
        program.output_type,
        conduit_semantic_catalog::qualified_near_quantity_type()
    );
    let mut host = StdHost::new();
    host.prepare_expression_realizations(&authored.expanded)
        .unwrap();
    let hosts = [host.advertisement().clone()];
    let placements =
        conduit_planner::default_expanded_placements(&authored.expanded, &hosts).unwrap();
    let boundaries = [
        (PortDirection::Input, "value"),
        (PortDirection::Output, "result"),
    ]
    .into_iter()
    .map(|(direction, port)| {
        (
            conduit_planner::ForeBoundaryKey {
                direction,
                front_port_id: port.into(),
                track: ConnectionTrack::Payload,
            },
            conduit_planner::ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: 32768,
            },
        )
    })
    .collect();
    let plan = conduit_planner::plan_expanded_authoring_with_options(
        &authored,
        &hosts,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        conduit_planner::PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 32768,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundaries,
    )
    .unwrap();
    (host, plan, program)
}
#[test]
fn installed_qualified_kernel_replays_cancellation_sensitive_arithmetic() {
    let (mut host, plan, program) = planned("0.2Hz");
    assert!(verify_plan(&plan));
    assert_eq!(
        plan.fragments[0].placements[0]
            .execution_profile_id
            .as_str(),
        qualified::PROFILE
    );
    let supplier = incoming("0.1Hz", "0.001Hz", NearQuantityAlgorithm::Binary32);
    let input = supplier.state.encoding.encoded();
    let mut outputs = Outputs(Vec::with_capacity(1));
    let report = host
        .run_external_plot_to(
            plan.fragments[0].clone(),
            &[ExternalForeInput {
                front_port_id: "value".into(),
                track: ConnectionTrack::Payload,
                bytes: input.to_vec(),
            }],
            &mut outputs,
            &mut Vec::new(),
            &mut NoTimer,
        )
        .unwrap();
    assert_eq!(outputs.0.len(), 1, "{report:?}");
    let kernel = report.kernel.unwrap();
    assert_eq!(kernel.post_play_start_allocations, 0);
    assert_eq!(
        kernel.value_allocation_capacity_before,
        kernel.value_allocation_capacity_after
    );
    let mut consumer = prepare(&program);
    let identity = consumer
        .program_digest()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let mut reader = crate::numerical_fore::PreparedQualifiedRecord::new(32768).unwrap();
    let tolerance = |value| {
        RationalQuantity::from_quantity(Quantity::parse_plot_literal(value).unwrap(), &mut work())
            .unwrap()
    };
    let basis = qualified::qualified_basis(&identity);
    let value = reader
        .verify_with_incoming(
            &outputs.0[0],
            input,
            tolerance("0.2Hz"),
            &mut consumer,
            basis,
            &mut work(),
        )
        .unwrap();
    assert_eq!(value.coordinate().bits(), 0);
    assert_eq!(
        reader.verify_with_incoming(
            &outputs.0[0],
            input,
            tolerance("0.01Hz"),
            &mut consumer,
            basis,
            &mut work(),
        ),
        Err(crate::numerical_fore::QualifiedRecordRefusal::InsufficientTolerance)
    );
    let PortableExpressionOperation::QualifiedQuantity { output, .. } = &program.root.operation
    else {
        panic!()
    };
    assert!(output.validate(&outputs.0[0]).is_err());
}
#[test]
fn old_output_never_advertises_an_unrepresentable_result() {
    let mut host = StdHost::new();
    let before = host.advertisement().clone();
    assert!(host
        .prepare_expression_realizations(&authored("0.2Hz", false).expanded)
        .is_err());
    assert_eq!(&before, host.advertisement());
}

#[test]
fn cancellation_refusal_and_foreign_binding_never_publish_a_partial_record() {
    let (mut host, plan, _) = planned("0.2Hz");
    let input = |value: &str| ExternalForeInput {
        front_port_id: "value".into(),
        track: ConnectionTrack::Payload,
        bytes: incoming(value, "0.001Hz", NearQuantityAlgorithm::Binary32)
            .state
            .encoding
            .encoded()
            .to_vec(),
    };
    let mut out = Outputs(Vec::with_capacity(1));
    let fragment = &plan.fragments[0];
    let stop = crate::RunControl::default();
    stop.request_stop(crate::RunControlRequestId::new("qualified-stop").unwrap())
        .unwrap();
    host.run_external_plot_controlled_to(
        fragment.clone(),
        &[input("0.1Hz")],
        &mut out,
        &mut Vec::new(),
        &mut NoTimer,
        &stop,
    )
    .unwrap();
    assert!(stop.accepted_stop_request().is_some());
    assert!(out.0.is_empty());
    let mut foreign = fragment.clone();
    foreign.placements[0].artifact_id = "foreign/qualified@1".into();
    assert!(host
        .run_external_plot_to(
            foreign,
            &[input("0.1Hz")],
            &mut out,
            &mut Vec::new(),
            &mut NoTimer
        )
        .is_err());
    assert!(out.0.is_empty());
    let error = host
        .run_external_plot_to(
            fragment.clone(),
            &[input("0.5Hz")],
            &mut out,
            &mut Vec::new(),
            &mut NoTimer,
        )
        .unwrap_err();
    assert!(error.contains("detail: 214"), "{error}");
    assert!(out.0.is_empty());
    let report = host
        .run_external_plot_to(
            fragment.clone(),
            &[input("0.1Hz")],
            &mut out,
            &mut Vec::new(),
            &mut NoTimer,
        )
        .unwrap();
    assert_eq!(out.0.len(), 1);
    assert_eq!(report.kernel.unwrap().post_play_start_allocations, 0);
}

#[test]
fn completed_qualified_call_waits_for_the_entire_record_under_pressure() {
    use conduit_kernel::{
        BoundedValueRef, HostCallDisposition, HostCallOutcome, PortId, RequestId, ValueRef,
    };
    let (_, _, program) = planned("0.2Hz");
    let mut prepared = qualified::Prepared::new(&program).unwrap();
    let supplier = incoming("0.1Hz", "0.001Hz", NearQuantityAlgorithm::Binary32);
    let input = supplier.state.encoding.encoded();
    let mut back = conduit_semantic_catalog::PureExpressionBack::new(16384);
    let source = ValueRef {
        slot: 1,
        generation: 1,
        byte_len: input.len() as u32,
    };
    let bytes = StepInputBytes::test_frame([Some(input)], None);
    let mut start = StepIo::test_frame([Some(source)], [false], [None], None, 8);
    let guard = crate::allocation_probe::begin();
    assert_eq!(back.step(&mut start, &bytes), StepOutcome::Progress);
    assert!(start.test_consumed(PortId(0)));
    let output = prepared.execute(input).unwrap();
    let n = output.len() as u32;
    let result = ValueRef {
        slot: 2,
        generation: 1,
        byte_len: n,
    };
    let complete = Some((
        RequestId(0),
        HostCallOutcome {
            disposition: HostCallDisposition::Completed,
            output: Some(BoundedValueRef::new(result, 32768).unwrap()),
            failure: None,
        },
    ));
    let bytes = StepInputBytes::test_frame([None], Some(output));
    for capacity in [None, Some(n - 1)] {
        let mut blocked = StepIo::test_frame([None], [false], [capacity], complete, 8);
        assert_eq!(back.step(&mut blocked, &bytes), StepOutcome::Await);
        assert!(!blocked.test_host_completion_consumed());
        assert_eq!(blocked.test_output(PortId(0)), None);
    }
    let mut ready = StepIo::test_frame([None], [false], [Some(n)], complete, 8);
    assert_eq!(back.step(&mut ready, &bytes), StepOutcome::Progress);
    assert!(ready.test_host_completion_consumed());
    assert_eq!(ready.test_output(PortId(0)), Some(result));
    assert_eq!(guard.finish(), 0);
}
