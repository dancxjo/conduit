//! Requested backing for the ordinary remote Cord materializer.
use conduit_core::*;
use conduit_plan_lowering::lowering::{
    fragment_lowering_layout, lower_plan_fragment, remote_fragment_lowering_layout, LoweringError,
};

#[allow(dead_code)]
#[path = "../../body/tests/common/admission_allocation_probe.rs"]
mod allocation_probe;
#[allow(dead_code)]
#[path = "../../core/tests/common/connection_plan.rs"]
mod connection_plan;
#[global_allocator]
static ALLOCATOR: allocation_probe::Allocator = allocation_probe::Allocator;

fn sealed(candidates: usize) -> Plan {
    let mut fixture = connection_plan::plan(true, 1);
    connection_plan::change_connection(&mut fixture, |connection| {
        for index in 1..candidates {
            let mut line = connection.admitted_lines[0].clone();
            line.line_id = format!("line/fallback-{index}").into();
            line.binding.binding_id = format!("binding/fallback-{index}").into();
            connection.admitted_lines.push(line);
        }
        if candidates > 1 {
            for line in &mut connection.admitted_lines {
                line.contract.continuation = LineContinuation::BoundedSessionReconciliation;
            }
            connection.selected_line = connection.admitted_lines.first().cloned();
        }
    });
    for fragment in &mut fixture.fragments {
        fragment.expected_sign = vec![
            ExpectedSign::PlanFragmentReceived,
            ExpectedSign::ConnectionTerminal(fragment.connections[0].connection_id.clone()),
            ExpectedSign::PlanTerminal,
        ];
        fragment.sign_storage_budget =
            mandatory_sign_storage_requirement(&fragment.expected_sign).unwrap();
    }
    seal_plan(
        PlotIdentity {
            source_document_id: fixture.source_document_id,
            checked_plot_id: fixture.checked_plot_id,
            expanded_plot_id: fixture.expanded_plot_id,
        },
        fixture.fragments,
    )
}

#[test]
fn both_directions_account_for_every_sealed_line_candidate_without_allocation() {
    for candidates in [1, 2] {
        let plan = sealed(candidates);
        assert!(verify_plan(&plan));
        for fragment in &plan.fragments {
            assert_eq!(
                fragment_lowering_layout(fragment),
                Err(LoweringError::UnsupportedOwnedLayout)
            );
            let (layout, probe) =
                allocation_probe::observe(|| remote_fragment_lowering_layout(fragment));
            assert_eq!((probe.allocations, probe.reallocations), (0, 0));
            let layout = layout.unwrap();
            let (lowered, probe) = allocation_probe::observe(|| lower_plan_fragment(fragment));
            let lowered = lowered.unwrap();
            assert_eq!(lowered.remote_endpoints.len(), candidates);
            assert_eq!(lowered.remote_endpoints.capacity(), candidates);
            assert_eq!(probe.retained_bytes(), layout.retained_owned_bytes);
            let targets: usize = lowered.routes.iter().map(|route| route.targets.len()).sum();
            assert_eq!(layout.route_targets, targets);
        }
    }
}

#[test]
fn remote_layout_requires_a_selected_line_in_the_original_candidate_order() {
    let mut plan = sealed(2);
    let fragment = &mut plan.fragments[0];
    fragment.connections[0].admitted_lines.swap(0, 1);
    let (result, probe) = allocation_probe::observe(|| remote_fragment_lowering_layout(fragment));
    assert_eq!(result, Err(LoweringError::UnsupportedOwnedLayout));
    assert_eq!((probe.allocations, probe.reallocations), (0, 0));
}

#[cfg(feature = "body-plan-binding")]
#[test]
fn exact_body_witness_lowers_remote_fragments_with_prepaid_bounds() {
    use conduit_body::{
        Body, BodyPlan, BodyPlayIdentity, BodyPlotPlan, BodyWorkset, PreparedBodyFragment,
        ResidentPlot,
    };
    use conduit_plan_lowering::lowering::{
        lower_prepared_body_fragment, prepared_body_fragment_lowering_bytes,
    };
    let plan = sealed(2);
    let plot = ResidentPlot::new(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
    );
    let workset = BodyWorkset::from_plots([plot.clone()]).unwrap();
    let body = Body::born_with_plots(workset, 1, "born".into()).unwrap();
    let wake = body.wake(1, "woke".into()).unwrap().1;
    let plan = BodyPlan::seal(&wake, vec![BodyPlotPlan { plot, plan }]).unwrap();
    let play = BodyPlayIdentity::bind(&plan, 1);
    for fragment in &plan.plots[0].plan.fragments {
        let scope = PreparedBodyFragment::prepare(&wake, &plan, &play, fragment).unwrap();
        let (required, probe) =
            allocation_probe::observe(|| prepared_body_fragment_lowering_bytes(scope));
        let required = required.unwrap();
        assert_eq!((probe.allocations, probe.reallocations), (0, 0));
        let (refused, probe) =
            allocation_probe::observe(|| lower_prepared_body_fragment(scope, required - 1));
        assert!(matches!(refused, Err(LoweringError::CapacityOverflow)));
        assert_eq!((probe.allocations, probe.reallocations), (0, 0));
        let (lowered, probe) =
            allocation_probe::observe(|| lower_prepared_body_fragment(scope, required));
        let lowered = lowered.unwrap();
        assert!(probe.peak_bytes <= required);
        assert_eq!(lowered, lower_plan_fragment(fragment).unwrap());
    }
}

#[test]
fn exact_hosted_shared_compute_metadata_fits_the_remote_layout() {
    let plan = sealed(1);
    let identity = PlotIdentity {
        source_document_id: plan.source_document_id,
        checked_plot_id: plan.checked_plot_id,
        expanded_plot_id: plan.expanded_plot_id,
    };
    let mut fragments = plan.fragments;
    let binding = ResourceBinding {
        pool_id: "fixture/compute-pool".into(),
        class_id: "conduit.resource/compute/shared-lane@1".into(),
        units: 1,
        protected: None,
        compute: Some(ComputeReservation {
            selected_lanes: 1,
            service_guarantee: ComputeServiceGuarantee::Shared,
            architecture_base_id: "fixture/hosted-compute".into(),
            architecture_base_kind: ArchitectureBaseKind::HostedOs,
            topology_group_id: Some("fixture/topology".into()),
            performance_class: Some("fixture/performance".into()),
            nominal_clock_hz: Some(1_000_000_000),
        }),
        content: None,
    };
    fragments[0].placements[0].resources.push(binding.clone());
    let plan = seal_plan(identity, fragments);
    assert!(verify_plan(&plan));
    let fragment = &plan.fragments[0];
    let (layout, planning) =
        allocation_probe::observe(|| remote_fragment_lowering_layout(fragment));
    assert_eq!((planning.allocations, planning.reallocations), (0, 0));
    let (lowered, observed) = allocation_probe::observe(|| lower_plan_fragment(fragment));
    assert_eq!(
        observed.retained_bytes(),
        layout.unwrap().retained_owned_bytes
    );
    assert!(lowered
        .unwrap()
        .identity
        .resources
        .iter()
        .any(|(_, _, actual)| actual == &binding));

    let mut unsupported = fragment.clone();
    unsupported.placements[0].resources[0]
        .compute
        .as_mut()
        .unwrap()
        .service_guarantee = ComputeServiceGuarantee::Exclusive;
    assert_eq!(
        remote_fragment_lowering_layout(&unsupported),
        Err(LoweringError::UnsupportedOwnedLayout),
    );
}
