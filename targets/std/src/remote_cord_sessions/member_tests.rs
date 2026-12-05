use super::*;
use conduit_body::{
    Body, BodyPlan, BodyPlayIdentity, BodyPlotPlan, BodyWorkset, ResidentPlot, Wake,
};
use conduit_core::{bind_active_play, seal_plan, PlanFragment, PlotIdentity};
use conduit_plan_lowering::lowering::lower_plan_fragment;
use conduit_protected_line::{ProtectedHandshake, SessionLimits};

use crate::remote_cord_sessions::RemoteCordSessions;

fn fixture(security: LineSecurity) -> (Wake, BodyPlan) {
    let exact = conduit_signal_conformance::exact_distributed_signal_plan().unwrap();
    let original = exact.plan;
    let mut fragments = original.fragments;
    for fragment in &mut fragments {
        for connection in &mut fragment.connections {
            connection.selected_line.as_mut().unwrap().contract.security = security;
            for line in &mut connection.admitted_lines {
                line.contract.security = security;
            }
        }
    }
    let plan = seal_plan(
        PlotIdentity {
            source_document_id: original.source_document_id,
            checked_plot_id: original.checked_plot_id,
            expanded_plot_id: original.expanded_plot_id,
        },
        fragments,
    );
    let plot = ResidentPlot::new(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
    );
    let workset = BodyWorkset::from_plots([plot.clone()]).unwrap();
    let body = Body::born_with_plots(workset, 1, "born".into()).unwrap();
    let wake = body.wake(1, "woke".into()).unwrap().1;
    let body_plan = BodyPlan::seal(&wake, vec![BodyPlotPlan { plot, plan }]).unwrap();
    (wake, body_plan)
}

fn endpoints(plan: &BodyPlan) -> (&PlanFragment, &PlanFragment) {
    let fragments = &plan.plots[0].plan.fragments;
    let line = fragments[0].connections[0].selected_line.as_ref().unwrap();
    let endpoint = |host| {
        fragments
            .iter()
            .find(|fragment| &fragment.host_id == host)
            .unwrap()
    };
    (
        endpoint(&line.binding.source.host_id),
        endpoint(&line.binding.sink.host_id),
    )
}

fn prepare(
    wake: &Wake,
    plan: &BodyPlan,
    global_sequence: u64,
    source_sequence: u64,
) -> Result<PreparedMemberCord, MemberCordRefusal> {
    let (source, sink) = endpoints(plan);
    let play = BodyPlayIdentity::bind(plan, global_sequence);
    let scope = |fragment| PreparedBodyFragment::prepare(wake, plan, &play, fragment).unwrap();
    let local_play = |fragment: &PlanFragment, sequence| {
        bind_active_play(
            &fragment.plan_id,
            &fragment.host_id,
            &fragment.boot_id,
            sequence,
        )
    };
    PreparedMemberCord::prepare(
        (scope(source), &local_play(source, source_sequence)),
        (scope(sink), &local_play(sink, 8)),
        &source.connections[0].connection_id,
        "transport/exact-selected-fixture".into(),
    )
}

fn protect(binding: &ProtectedBinding) -> (ProtectedSession, ProtectedSession) {
    protect_with_capacity(binding, 1_024)
}

fn protect_with_capacity(
    binding: &ProtectedBinding,
    maximum_payload_bytes: u32,
) -> (ProtectedSession, ProtectedSession) {
    let limits = SessionLimits {
        maximum_payload_bytes,
        maximum_frames_per_direction: 16,
        maximum_bytes_per_direction: 32_768,
    };
    let mut source =
        ProtectedHandshake::new(Role::Initiator, binding, limits, [7; 32], [1; 32]).unwrap();
    let mut sink =
        ProtectedHandshake::new(Role::Responder, binding, limits, [7; 32], [2; 32]).unwrap();
    let mut first = [0; 192];
    let len = source.next_message_bytes().unwrap();
    source.write_message(&mut first[..len]).unwrap();
    sink.read_message(&first[..len]).unwrap();
    let mut reply = [0; 192];
    let len = sink.next_message_bytes().unwrap();
    sink.write_message(&mut reply[..len]).unwrap();
    source.read_message(&reply[..len]).unwrap();
    (source.finish().unwrap(), sink.finish().unwrap())
}

#[test]
fn protected_traffic_is_admitted_only_for_the_exact_prepared_plays() {
    let (wake, plan) = fixture(LineSecurity::AuthenticatedEncrypted);
    let prepared_source = prepare(&wake, &plan, 2, 7).unwrap();
    let prepared_sink = prepare(&wake, &plan, 2, 7).unwrap();
    let (source, sink) = protect(prepared_source.protected_binding());
    let (foreign_global, _) = protect(prepare(&wake, &plan, 3, 7).unwrap().protected_binding());
    let (_, foreign_fragment) = protect(prepare(&wake, &plan, 2, 9).unwrap().protected_binding());
    let (source_fragment, sink_fragment) = endpoints(&plan);
    let lower = |fragment| lower_plan_fragment(fragment).unwrap();
    let mut source_sessions =
        RemoteCordSessions::prepare(source_fragment, &lower(source_fragment)).unwrap();
    let mut sink_sessions =
        RemoteCordSessions::prepare(sink_fragment, &lower(sink_fragment)).unwrap();
    let source_endpoint = source_sessions.iter().next().unwrap();
    let sink_endpoint = sink_sessions.iter().next().unwrap();
    let source_play = bind_active_play(
        &source_fragment.plan_id,
        &source_fragment.host_id,
        &source_fragment.boot_id,
        7,
    );
    let sink_play = bind_active_play(
        &sink_fragment.plan_id,
        &sink_fragment.host_id,
        &sink_fragment.boot_id,
        8,
    );
    assert!(matches!(
        prepare(&wake, &plan, 2, 7).unwrap().admit_endpoint(
            foreign_global,
            &source_play,
            source_endpoint
        ),
        Err(MemberCordRefusal::Channel)
    ));
    assert!(matches!(
        prepare(&wake, &plan, 2, 7).unwrap().admit_endpoint(
            foreign_fragment,
            &sink_play,
            sink_endpoint
        ),
        Err(MemberCordRefusal::Channel)
    ));
    for capacity in [16, 2_048] {
        let prepared = prepare(&wake, &plan, 2, 7).unwrap();
        let (channel, _) = protect_with_capacity(prepared.protected_binding(), capacity);
        assert!(matches!(
            prepared.admit_endpoint(channel, &source_play, source_endpoint),
            Err(MemberCordRefusal::Channel)
        ));
    }

    let mut source = prepared_source
        .admit_endpoint(source, &source_play, source_endpoint)
        .unwrap();
    let mut sink = prepared_sink
        .admit_endpoint(sink, &sink_play, sink_endpoint)
        .unwrap();
    let stale_sink = bind_active_play(
        &sink_fragment.plan_id,
        &sink_fragment.host_id,
        &sink_fragment.boot_id,
        9,
    );
    assert_eq!(
        sink.check_play(&stale_sink),
        Err(MemberCordRefusal::Preparation)
    );
    let source_endpoint = source_sessions.get_mut(source.endpoint()).unwrap();
    let sink_endpoint = sink_sessions.get_mut(sink.endpoint()).unwrap();
    let mut scratch = [0; 2_048];
    let mut frame = [0; 2_112];
    assert_eq!(
        source.send_on(source_endpoint, None, &mut scratch, &mut []),
        Err(MemberCordRefusal::Transport(
            ProtectedLineError::OutputTooSmall
        ))
    );
    let length = source
        .send_on(source_endpoint, None, &mut scratch, &mut frame)
        .unwrap();
    assert!(matches!(
        sink.receive_on(sink_endpoint, &frame[..length], &mut scratch)
            .unwrap()
            .message,
        SessionMessage::Hello(_)
    ));
    let length = sink
        .send_on(sink_endpoint, None, &mut scratch, &mut frame)
        .unwrap();
    assert!(matches!(
        source
            .receive_on(source_endpoint, &frame[..length], &mut scratch)
            .unwrap()
            .message,
        SessionMessage::Hello(_)
    ));
    let length = source
        .send_on(
            source_endpoint,
            Some(SessionMessage::Ready),
            &mut scratch,
            &mut frame,
        )
        .unwrap();
    assert_eq!(
        sink.receive_on(sink_endpoint, &frame[..length], &mut scratch)
            .unwrap()
            .message,
        SessionMessage::Ready
    );
    let length = sink
        .send_on(
            sink_endpoint,
            Some(SessionMessage::Ready),
            &mut scratch,
            &mut frame,
        )
        .unwrap();
    assert_eq!(
        source
            .receive_on(source_endpoint, &frame[..length], &mut scratch)
            .unwrap()
            .message,
        SessionMessage::Ready
    );
    assert!(source_endpoint.machine().is_active());
    assert!(sink_endpoint.machine().is_active());

    let offered = SessionMessage::Offered {
        sequence: 0,
        payload: &[1],
    };
    let length = source
        .send_on(source_endpoint, Some(offered), &mut scratch, &mut frame)
        .unwrap();
    assert_eq!(
        sink.receive_on(sink_endpoint, &frame[..length], &mut scratch)
            .unwrap()
            .message,
        offered
    );
    assert!(matches!(
        sink.receive_on(sink_endpoint, &frame[..length], &mut scratch),
        Err(MemberCordRefusal::Transport(ProtectedLineError::Replay))
    ));
}

#[test]
fn plaintext_cannot_be_promoted_to_an_authenticated_member_cord() {
    let (wake, plan) = fixture(LineSecurity::PlaintextNetwork);
    assert!(matches!(
        prepare(&wake, &plan, 2, 7),
        Err(MemberCordRefusal::Preparation)
    ));
}

#[test]
fn workspace_funds_exact_frames_on_the_original_current_host() {
    use crate::kernel_preparation::ImageMemoryLease;
    use std::sync::atomic::Ordering;

    let (wake, plan) = fixture(LineSecurity::AuthenticatedEncrypted);
    let prepared = prepare(&wake, &plan, 2, 7).unwrap();
    let actual = conduit_signal_conformance::distributed_std_source_advertisement();
    let limits = SessionLimits {
        maximum_payload_bytes: 1_024,
        maximum_frames_per_direction: 16,
        maximum_bytes_per_direction: 32_768,
    };
    let layout = prepared.workspace_layout(limits).unwrap();
    let required = layout.backing_bytes() + ImageMemoryLease::owned_backing_bytes();
    let make = |heap_bytes: usize| {
        let mut host = crate::StdHost::from_advertisement(actual.clone()).unwrap();
        host.kernel_resources
            .bind_image_bounds(&conduit_host_make::HostBounds {
                static_memory_bytes: 1,
                heap_arena_bytes: heap_bytes as u64,
                queue_items: 1,
                buffered_bytes: 1,
                active_instances: 1,
                operation_slots: 1,
                timer_slots: 1,
                line_sessions: 1,
                evidence_items: 1,
            })
            .unwrap();
        host
    };
    let baseline = make(2 * required)
        .kernel_resources
        .image_memory_observer()
        .load(Ordering::Acquire);
    let short = make(baseline + required - 1);
    let observed = short.kernel_resources.image_memory_observer();
    let baseline = observed.load(Ordering::Acquire);
    assert!(matches!(
        short.prepare_member_cord_workspace(&prepared, limits),
        Err(MemberCordRefusal::Workspace)
    ));
    assert_eq!(observed.load(Ordering::Acquire), baseline);

    let host = make(baseline + required);
    let observed = host.kernel_resources.image_memory_observer();
    let baseline = observed.load(Ordering::Acquire);
    let probe = crate::allocation_probe::begin();
    let workspace = host
        .prepare_member_cord_workspace(&prepared, limits)
        .unwrap();
    assert_eq!(probe.finish_bytes(), required);
    assert_eq!(observed.load(Ordering::Acquire), baseline + required);
    drop(workspace);
    assert_eq!(observed.load(Ordering::Acquire), baseline);

    let mut stale = actual;
    stale.offer_generation.0 += 1;
    let stale_host = crate::StdHost::from_advertisement(stale).unwrap();
    assert!(matches!(
        stale_host.prepare_member_cord_workspace(&prepared, limits),
        Err(MemberCordRefusal::Preparation)
    ));
}

#[test]
fn relay_candidate_must_name_the_exact_prepared_member_cord() {
    use conduit_protected_line::{
        ProtectedSessionPolicy, RelayCandidateBounds, RelayCandidateDescriptor,
        RelayCandidateError, RelayCandidateIdentity, RelayCandidateSecrets, RelayEndpointRole,
        RELAY_CANDIDATE_SCHEMA, RELAY_SERVICE_IMPLEMENTATION_ID,
    };

    let (wake, plan) = fixture(LineSecurity::AuthenticatedEncrypted);
    let cord = prepare(&wake, &plan, 2, 7).unwrap();
    let actual = conduit_signal_conformance::distributed_std_source_advertisement();
    let binding = cord.protected_binding();
    let identity = RelayCandidateIdentity {
        schema: RELAY_CANDIDATE_SCHEMA.into(),
        relay_implementation_id: RELAY_SERVICE_IMPLEMENTATION_ID.into(),
        relay_locator: "wss://example.invalid/relay".into(),
        relay_server_identity: "example.invalid".into(),
        certificate_binding_sha256: [4; 32],
        negotiation_id: binding.negotiation_id.clone(),
        route_id: binding.candidate_binding.clone(),
        role: RelayEndpointRole::First,
        endpoint_binding: "fixture/source".into(),
        session_binding: binding.clone(),
        expires_at_millis: 100,
    };
    let bounds = RelayCandidateBounds {
        maximum_protected_frame_bytes: 1058,
        maximum_attempts: 1,
        attempt_timeout_millis: 100,
        protected_session: ProtectedSessionPolicy {
            traffic: SessionLimits {
                maximum_payload_bytes: 1024,
                maximum_frames_per_direction: 8,
                maximum_bytes_per_direction: 8192,
            },
            maximum_simultaneous_sessions: 1,
            maximum_pending_frames_per_session: 1,
            handshake_work_units: 2,
            handshake_timeout_millis: 100,
            idle_timeout_millis: 100,
        },
    };
    let candidate = |identity| {
        RelayCandidateDescriptor::new(
            identity,
            bounds,
            RelayCandidateSecrets::new([1; 32], [2; 32]),
            10,
        )
        .unwrap()
    };
    assert_eq!(
        cord.validate_relay_candidate(&actual, &candidate(identity.clone()), 10),
        Ok(Role::Initiator)
    );
    assert_eq!(
        cord.validate_relay_candidate(&actual, &candidate(identity.clone()), 100),
        Err(MemberCordRefusal::Relay(RelayCandidateError::Expired))
    );
    let mut other = identity;
    other.session_binding.responder.boot_id = "stale-peer-boot".into();
    assert_eq!(
        cord.validate_relay_candidate(&actual, &candidate(other), 10),
        Err(MemberCordRefusal::Relay(
            RelayCandidateError::BindingMismatch
        ))
    );
}

#[test]
fn prepared_member_establishes_protected_channel_over_bounded_loopback() {
    use crate::body_clock_line::ProtectedTcpFrameCarrier;
    use conduit_protected_line::{establish_protected_session, ProtectedSessionPolicy};
    use std::{
        net::{TcpListener, TcpStream},
        time::Duration,
    };

    let (wake, plan) = fixture(LineSecurity::AuthenticatedEncrypted);
    let (source, sink) = endpoints(&plan);
    let mut host = crate::StdHost::from_advertisement(
        conduit_signal_conformance::distributed_std_source_advertisement(),
    )
    .unwrap();
    let local = host.prepare_remote_fragment(source).unwrap();
    let endpoint = local.sessions().iter().next().unwrap().endpoint;
    let play = BodyPlayIdentity::bind(&plan, 2);
    let scope = |fragment| PreparedBodyFragment::prepare(&wake, &plan, &play, fragment).unwrap();
    let sink_play = bind_active_play(&sink.plan_id, &sink.host_id, &sink.boot_id, 8);
    let cord = PreparedMemberCord::prepare(
        (scope(source), local.identity()),
        (scope(sink), &sink_play),
        &source.connections[0].connection_id,
        "transport/loopback-fixture".into(),
    )
    .unwrap();
    let policy = ProtectedSessionPolicy {
        traffic: SessionLimits {
            maximum_payload_bytes: 1024,
            maximum_frames_per_direction: 8,
            maximum_bytes_per_direction: 8192,
        },
        maximum_simultaneous_sessions: 1,
        maximum_pending_frames_per_session: 1,
        handshake_work_units: 2,
        handshake_timeout_millis: 2000,
        idle_timeout_millis: 2000,
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut tcp = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let binding = cord.protected_binding().clone();
    let timeout = Duration::from_secs(2);
    let peer = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut carrier = ProtectedTcpFrameCarrier::new(&mut stream, timeout);
        establish_protected_session(
            &mut carrier,
            Role::Responder,
            &binding,
            policy,
            [3; 32],
            [5; 32],
        )
        .unwrap();
    });
    let mut carrier = ProtectedTcpFrameCarrier::new(&mut tcp, timeout);
    let channel = cord
        .establish_on_carrier(&local, endpoint, &mut carrier, policy, [3; 32], [4; 32])
        .unwrap();
    assert_eq!(channel.endpoint(), endpoint);
    assert_eq!(channel.channel_evidence().role, Role::Initiator);
    assert_eq!(channel.channel_evidence().sent_frames, 0);
    peer.join().unwrap();
    host.release_remote_fragment(local).unwrap();
}
