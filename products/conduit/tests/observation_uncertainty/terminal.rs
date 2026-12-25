//! Check the one-shot child execution against its own Plan and lowered ports.
//! A failed Step records BackFailed. It does not publish an abnormal payload.
use super::*;
use conduit_composite::KernelCompositeTerminal;
use conduit_kernel::{KernelEventKind as Event, PortId as KernelPort};

pub(super) fn assert_outcome(kernel: &mut KernelCompositeHost, failed_child: Option<usize>) {
    let plan = &kernel.definition().internal_plan;
    let [fragment] = plan.fragments.as_slice() else {
        panic!("one observation Host")
    };
    assert_eq!(fragment.plan_id, plan.plan_id);
    assert_eq!(fragment.source_document_id, plan.source_document_id);
    assert_eq!(fragment.checked_plot_id, plan.checked_plot_id);
    assert_eq!(fragment.expanded_plot_id, plan.expanded_plot_id);
    let play = bind_active_play(&plan.plan_id, &fragment.host_id, &fragment.boot_id, 0);
    assert!(play.has_canonical_id());
    assert_eq!(kernel.active_plays().len(), 1);
    assert_eq!(
        kernel.active_plays().get(&fragment.host_id),
        Some(&play.active_play_id)
    );
    if let Some(child) = failed_child {
        assert_eq!(kernel.child_identity(child), Some(&fragment.host_id));
    }
    let (lowered, _) =
        conduit_plan_lowering::lowering::lower_plan_fragment_from_plan(plan, &fragment.fragment_id)
            .unwrap();
    assert_eq!(lowered.identity.plan_id, plan.plan_id);
    assert_eq!(lowered.identity.fragment_id, fragment.fragment_id);
    let [node] = lowered.nodes.as_slice() else {
        panic!("one declared-distance node")
    };
    let [gear] = fragment.placements.as_slice() else {
        panic!("one selected Back")
    };
    assert_eq!(node.placement_id, gear.placement_id);
    assert_eq!(
        lowered.identity.placement_for_node(node.node),
        Some(&gear.placement_id)
    );
    assert_eq!(fragment.fore_ports.len(), 2);
    let port = |name: &str, direction: PortDirection, kind: &str| -> KernelPort {
        let fore = fragment
            .fore_ports
            .iter()
            .find(|f| f.front_port_id == port_id(name))
            .unwrap();
        assert_eq!(fore.direction, direction);
        assert_eq!(fore.placement_id, gear.placement_id);
        assert_eq!(fore.track, ConnectionTrack::Payload);
        assert_eq!(fore.value_kind, kind_id(kind));
        let ports = if direction == PortDirection::Input {
            &node.inputs
        } else {
            &node.outputs
        };
        let [local] = ports.as_slice() else {
            panic!("one port per direction")
        };
        assert_eq!(local.node, node.node);
        assert_eq!(local.port_id, fore.gear_port_id);
        assert_eq!(local.value_kind, fore.value_kind);
        local.port
    };
    let input = port("sample", PortDirection::Input, DECLARATION_KIND);
    let output = port("result", PortDirection::Output, PROJECTED_KIND);
    let signs = kernel.signs();
    assert_eq!(signs.len(), 1);
    let events = &signs[&fragment.host_id];
    assert!(events
        .windows(2)
        .all(|w| w[0].sequence.checked_add(1) == Some(w[1].sequence)));
    let one = |kind, expected_port| {
        let mut matching = events.iter().filter(|e| e.kind == kind);
        let event = matching
            .next()
            .unwrap_or_else(|| panic!("missing {kind:?}"));
        assert!(matching.next().is_none(), "duplicate {kind:?}");
        assert_eq!(event.node, node.node);
        assert_eq!(event.port, expected_port);
        event.sequence
    };
    let admitted = one(Event::RemoteInputAdmitted, Some(input));
    assert!(events.iter().all(|e| !matches!(
        e.kind,
        Event::SemanticAbnormal
            | Event::SemanticAbnormalRecovered
            | Event::RunCancelled
            | Event::CancellationRequested
            | Event::InputAbnormal
    )));
    let mut abnormal = ValuePayload {
        value_kind: kind_id(TERMINAL_INFO_ID),
        encoded: Vec::with_capacity(TERMINAL_INFO_ENCODED_LEN),
    };
    let sink = port_id("result");
    let terminal = kernel.output_terminal_into(&sink, &mut abnormal).unwrap();
    assert!(abnormal.encoded.is_empty());
    if failed_child.is_some() {
        let failed = one(Event::BackFailed, None);
        assert!(admitted < failed);
        assert_eq!(events.last().unwrap().sequence, failed);
        assert!(events.iter().all(|e| !matches!(
            e.kind,
            Event::BackCompleted
                | Event::RemoteValueOffered
                | Event::RemoteValueAccepted
                | Event::RemoteValueDelivered
                | Event::RemoteOutputClosed
        )));
        assert_eq!(terminal, None);
    } else {
        let offered = one(Event::RemoteValueOffered, Some(output));
        let delivered = one(Event::RemoteValueDelivered, Some(output));
        let closed = one(Event::RemoteOutputClosed, Some(output));
        let completed = one(Event::BackCompleted, None);
        assert!(admitted < offered && offered < delivered);
        assert!(admitted < closed && closed < completed);
        assert!(events.iter().all(|e| e.kind != Event::BackFailed));
        assert_eq!(terminal, Some(KernelCompositeTerminal::Normal));
    }
    let mut extra = ValuePayload {
        value_kind: kind_id(PROJECTED_KIND),
        encoded: Vec::with_capacity(PROJECTED_MAX),
    };
    assert_eq!(kernel.output_into(&sink, &mut extra).unwrap(), None);
    assert!(extra.encoded.is_empty());
}
