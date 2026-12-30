use crate::{
    plot_source,
    product_execution::{ProductExecutionContext, ProductRuntime},
    std_websocket_line as two_std_line,
};
use conduit_core::{BaseImplementationId, BootId, GearId, HostId, OfferGeneration};
use conduit_planner::{PlacementChoice, PlacementChoices};
use conduit_std_host::{StdHost, StdHostConfig};
use conduit_wire::{SessionBinding, SessionMachine, SessionRole};
use std::{collections::BTreeMap, path::PathBuf};

fn plot() -> conduit_plot::ExpandedCanonicalPlot {
    plot_source::load(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plots/signal-demo/main.conduit"),
    )
    .unwrap()
    .expand_entry()
    .unwrap()
}

fn planned() -> (ProductExecutionContext, conduit_core::Plan) {
    let context = two_std_line::context().unwrap();
    let plan = context
        .plan_with_placements(&plot(), &two_std_line::placements(&plot()).unwrap())
        .unwrap();
    (context, plan)
}

fn binding(plan: &conduit_core::Plan) -> SessionBinding {
    let source = plan
        .fragments
        .iter()
        .find(|fragment| fragment.host_id.as_str() == two_std_line::SOURCE_HOST)
        .unwrap();
    let sink = plan
        .fragments
        .iter()
        .find(|fragment| fragment.host_id.as_str() == two_std_line::SINK_HOST)
        .unwrap();
    SessionBinding::from_planned_connection(
        plan.plan_id.clone(),
        source.fragment_id.clone(),
        sink.fragment_id.clone(),
        &source.connections[0],
    )
    .unwrap()
}

#[test]
fn body_line_executor_runs_two_std_kernels_over_exact_line() {
    let source = include_str!("../../../plots/signal-demo/main.conduit").to_ascii_lowercase();
    for forbidden in [
        "host",
        "boot",
        "websocket",
        "address",
        "process",
        "transport",
    ] {
        assert!(!source.contains(forbidden), "Plot contains {forbidden}");
    }
    let (_, plan) = planned();
    let selected_line = plan.fragments[0].connections[0]
        .selected_line
        .as_ref()
        .unwrap();
    assert_eq!(
        selected_line.binding.limits.maximum_frame_bytes,
        two_std_line::PRODUCT_WEBSOCKET_MAXIMUM_FRAME_BYTES
    );
    assert!(
        selected_line.binding.limits.maximum_frame_bytes
            >= selected_line.binding.limits.maximum_payload_bytes
    );
    let evidence = two_std_line::execute(&plan).unwrap();
    assert_eq!(evidence.received, 16);
    assert_eq!(evidence.pressure_retries, 1);
    assert_eq!(plan.fragments.len(), 2);
    assert!(plan.fragments.iter().all(|fragment| fragment.connections[0]
        .selected_line
        .as_ref()
        .unwrap()
        .line_id
        .as_str()
        == "body-line/product/std-source/product/std-sink"));
}

#[test]
fn wrong_boot_and_missing_peer_truth_refuse_planning() {
    let source = two_std_line::host(two_std_line::SOURCE_HOST);
    let sink = two_std_line::host(two_std_line::SINK_HOST);
    let mut stale = two_std_line::line_offer(&source, &sink);
    stale.binding.sink.boot_id = BootId::from("stale-boot");
    let context = ProductExecutionContext::new(
        vec![source.advertisement().clone(), sink.advertisement().clone()],
        vec![ProductRuntime::std(source), ProductRuntime::std(sink)],
        vec![BaseImplementationId::from(
            "conduit.base/websocket-rfc6455@1",
        )],
        vec![stale],
    )
    .unwrap();
    assert!(context
        .plan_with_placements(&plot(), &two_std_line::placements(&plot()).unwrap())
        .is_err());

    let source = two_std_line::host(two_std_line::SOURCE_HOST);
    let sink = two_std_line::host(two_std_line::SINK_HOST);
    let absent = ProductExecutionContext::new(
        vec![source.advertisement().clone(), sink.advertisement().clone()],
        vec![ProductRuntime::std(source), ProductRuntime::std(sink)],
        vec![BaseImplementationId::from(
            "conduit.base/websocket-rfc6455@1",
        )],
        Vec::new(),
    )
    .unwrap();
    assert!(absent
        .plan_with_placements(&plot(), &two_std_line::placements(&plot()).unwrap())
        .is_err());
}

#[test]
fn stale_session_and_duplicate_frame_are_machine_readable_refusals() {
    let (_, plan) = planned();
    let exact = binding(&plan);
    let mut sink = SessionMachine::new(exact.clone(), SessionRole::Sink).unwrap();
    sink.admit_inbound(exact.hello_frame()).unwrap();
    assert_eq!(
        sink.admit_inbound(exact.hello_frame()),
        Err(conduit_wire::WireError::DuplicateFrame)
    );

    let mut stale = exact.clone();
    stale.plan_id = conduit_core::PlanId::from("stale-plan-session");
    let mut exact_sink = SessionMachine::new(exact.clone(), SessionRole::Sink).unwrap();
    assert_eq!(
        exact_sink.admit_inbound(stale.hello_frame()),
        Err(conduit_wire::WireError::PlanMismatch)
    );
}

#[test]
fn absent_runtime_peer_reaches_bounded_transport_refusal() {
    let listener =
        conduit_std_host::websocket::NativeWebSocketListener::bind_loopback(2048).unwrap();
    assert!(matches!(
        listener.accept_with_timeout(std::time::Duration::from_millis(1)),
        Err(conduit_std_host::websocket::NativeWebSocketError::AcceptDeadline)
    ));
}

#[test]
fn old_plan_refuses_after_current_host_truth_changes() {
    let (_, plan) = planned();
    let source = two_std_line::host(two_std_line::SOURCE_HOST);
    let replacement = StdHost::new_with_config(StdHostConfig {
        host_id: HostId::from(two_std_line::SINK_HOST),
        boot_id: BootId::from("product/std-sink/boot-2"),
        offer_generation: OfferGeneration(2),
    });
    let mut current = ProductExecutionContext::new(
        vec![
            source.advertisement().clone(),
            replacement.advertisement().clone(),
        ],
        vec![
            ProductRuntime::std(source),
            ProductRuntime::std(replacement),
        ],
        vec![BaseImplementationId::from(
            "conduit.base/websocket-rfc6455@1",
        )],
        Vec::new(),
    )
    .unwrap();
    let error = current.execute(plan, &mut Vec::new()).err().unwrap();
    assert!(error.contains("stale Boot/offer identity"), "{error}");
}

#[test]
fn alternate_legal_placement_preserves_all_plot_identities() {
    let (_, remote) = planned();
    let source = two_std_line::host(two_std_line::SOURCE_HOST);
    let sink = two_std_line::host(two_std_line::SINK_HOST);
    let context = ProductExecutionContext::new(
        vec![source.advertisement().clone(), sink.advertisement().clone()],
        vec![ProductRuntime::std(source), ProductRuntime::std(sink)],
        vec![
            BaseImplementationId::from("conduit.base/local@1"),
            BaseImplementationId::from("conduit.base/websocket-rfc6455@1"),
        ],
        vec![two_std_line::line_offer(
            &two_std_line::host(two_std_line::SOURCE_HOST),
            &two_std_line::host(two_std_line::SINK_HOST),
        )],
    )
    .unwrap();
    let local = PlacementChoices {
        by_gear: BTreeMap::from([
            (
                GearId::from("signal-demo/pulse"),
                PlacementChoice {
                    host_id: HostId::from(two_std_line::SOURCE_HOST),
                    capability_id: "pulse-1".into(),
                },
            ),
            (
                GearId::from("signal-demo/show"),
                PlacementChoice {
                    host_id: HostId::from(two_std_line::SOURCE_HOST),
                    capability_id: "stdout-show-1".into(),
                },
            ),
        ]),
    };
    let local = context.plan_with_placements(&plot(), &local).unwrap();
    assert_eq!(remote.source_document_id, local.source_document_id);
    assert_eq!(remote.checked_plot_id, local.checked_plot_id);
    assert_eq!(remote.expanded_plot_id, local.expanded_plot_id);
}

#[test]
fn installed_body_line_supports_transport_conformance_only() {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../proof/fixtures");
    let mut context = crate::body_product::prepare(&fixtures.join("bodies/std-line.body.conduit"))
        .unwrap()
        .context;
    let placements = fixtures.join("placements/std-body-line.placements");
    let plan = context
        .plan(&plot(), Some(placements.to_str().unwrap()))
        .unwrap();
    let line = &plan.fragments[0].connections[0]
        .selected_line
        .as_ref()
        .unwrap()
        .line_id;
    assert_eq!(
        line.as_str(),
        "body-line/body:std-line/host/clock/body:std-line/host/serial"
    );
    let mut output = Vec::new();
    let refusal = context.execute(plan.clone(), &mut output).err().unwrap();
    assert!(
        refusal.contains("unsupported remote execution"),
        "{refusal}"
    );
    assert!(output.is_empty());

    // Transport evidence remains independently executable under cfg(test).
    let evidence = two_std_line::execute(&plan).unwrap();
    assert_eq!(evidence.received, 16);
    assert_eq!(evidence.pressure_retries, 1);
}
