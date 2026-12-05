//! Qualification of funded member preparation and original owner commit.
use super::{host, FixedClock};
use crate::{AdmittedRemoteFragment, StdHost};
use conduit_body::{
    Body, BodyBiographyEvidence, BodyMembership, BodyPlan, BodyPlanTimeAdmission, BodyPlayIdentity,
    Wake,
};
use conduit_core::{HostAdvertisement, MonotonicInstant, SignId};

pub(super) fn prepare_and_start(
    body: Body,
    awake_body: Body,
    wake: &Wake,
    body_plan: &BodyPlan,
    admission: &BodyPlanTimeAdmission,
    hosts: [&mut StdHost; 3],
    samples: &[MonotonicInstant; 3],
) -> [AdmittedRemoteFragment; 3] {
    let [source_host, middle_host, sink_host] = hosts;
    let [source, middle, sink] = [
        source_host.advertisement().clone(),
        middle_host.advertisement().clone(),
        sink_host.advertisement().clone(),
    ];
    let fragment = |host: &HostAdvertisement| {
        body_plan.plots[0]
            .plan
            .fragments
            .iter()
            .find(|fragment| fragment.host_id == host.host_id)
            .unwrap()
    };
    let mut owner = host("remote-flow-original-owner");
    let global_play = owner.prospective_body_play(wake, body_plan).unwrap();
    assert!(source_host
        .prepare_member_fragments(
            wake,
            body_plan,
            &global_play,
            None,
            &mut FixedClock(samples[0].clone()),
        )
        .is_err());
    let mut source_preparation = source_host
        .prepare_member_fragments(
            wake,
            body_plan,
            &global_play,
            Some(admission),
            &mut FixedClock(samples[0].clone()),
        )
        .unwrap();
    assert!(middle_host
        .release_member_fragment_preparation(&mut source_preparation)
        .is_err());
    assert!(source_host
        .prepare_remote_fragment(fragment(&source))
        .err()
        .unwrap()
        .contains("combined active-instance limit exceeded"));
    let mut middle_preparation = middle_host
        .prepare_member_fragments(
            wake,
            body_plan,
            &global_play,
            Some(admission),
            &mut FixedClock(samples[1].clone()),
        )
        .unwrap();
    let mut sink_preparation = sink_host
        .prepare_member_fragments(
            wake,
            body_plan,
            &global_play,
            Some(admission),
            &mut FixedClock(samples[2].clone()),
        )
        .unwrap();
    for (host, ticket) in [
        (&source, &source_preparation),
        (&middle, &middle_preparation),
        (&sink, &sink_preparation),
    ] {
        assert_eq!(ticket.receipt().global_play, global_play);
        assert_eq!(ticket.receipt().host_id, host.host_id);
        let [receipt] = ticket.receipt().fragments.as_slice() else {
            panic!("exactly one local fragment expected");
        };
        assert_eq!(receipt.fragment_id, fragment(host).fragment_id);
        assert_eq!(
            &receipt.play,
            ticket.fragment(&receipt.fragment_id).unwrap().identity()
        );
    }

    let members = [
        (&source, source_preparation.receipt()),
        (&middle, middle_preparation.receipt()),
        (&sink, sink_preparation.receipt()),
    ];
    assert!(owner
        .acknowledge_member_fragment_preparations(wake, body_plan, &members[..2])
        .is_err());
    assert!(owner
        .acknowledge_member_fragment_preparations(
            wake,
            body_plan,
            &[members[0], members[0], members[2]]
        )
        .is_err());
    let mut stale = sink.clone();
    stale.boot_id = "remote-flow-stale-boot".into();
    assert!(owner
        .acknowledge_member_fragment_preparations(
            wake,
            body_plan,
            &[members[0], members[1], (&stale, sink_preparation.receipt())]
        )
        .is_err());
    let (acknowledged, started) = owner
        .acknowledge_member_fragment_preparations(wake, body_plan, &members)
        .unwrap();
    assert_eq!(acknowledged, global_play);
    assert!(owner
        .acknowledge_member_fragment_preparations(wake, body_plan, &members)
        .is_err());

    let retain = |play: &BodyPlayIdentity, started| {
        let membership = BodyMembership::new(body.body_id.clone()).unwrap();
        let mut history =
            BodyBiographyEvidence::born(body.clone(), membership, "flow".into()).unwrap();
        let next = history.records.last().unwrap().sequence + 1;
        history
            .append_wake(awake_body.clone(), started, next)
            .unwrap();
        crate::body_execution::CommittedBodyStartup::from_retained(&history, body_plan, play)
            .unwrap()
    };
    let foreign_play = BodyPlayIdentity::bind(body_plan, global_play.play_sequence + 1);
    let foreign_wake = wake
        .clone()
        .body_plan_ready(body_plan, SignId::from("remote-flow/foreign-ready"))
        .unwrap()
        .body_play_started(
            body_plan,
            &foreign_play,
            SignId::from("remote-flow/foreign-started"),
        )
        .unwrap();
    let foreign_start = retain(&foreign_play, foreign_wake);
    assert!(sink_host
        .commit_member_fragment_preparation(&mut sink_preparation, body_plan, &foreign_start)
        .is_err());
    let startup = retain(&global_play, started);
    let source_runtime = source_host
        .commit_member_fragment_preparation(&mut source_preparation, body_plan, &startup)
        .unwrap()
        .pop()
        .unwrap();
    let middle_runtime = middle_host
        .commit_member_fragment_preparation(&mut middle_preparation, body_plan, &startup)
        .unwrap()
        .pop()
        .unwrap();
    let sink_runtime = sink_host
        .commit_member_fragment_preparation(&mut sink_preparation, body_plan, &startup)
        .unwrap()
        .pop()
        .unwrap();
    assert!(sink_host
        .commit_member_fragment_preparation(&mut sink_preparation, body_plan, &startup)
        .is_err());
    [source_runtime, middle_runtime, sink_runtime]
}

/// Use the actual prepared Tick runtime and authenticate its endpoint over
/// bounded native TCP. The peer implements only the handshake in this fixture.
pub(super) fn check_loopback_handshake(
    cord: crate::remote_cord_sessions::member::PreparedMemberCord,
    local: &AdmittedRemoteFragment,
    endpoint: conduit_kernel::RemoteEndpointId,
) {
    use crate::body_clock_line::ProtectedTcpFrameCarrier;
    use conduit_protected_line::{establish_protected_session, Role};
    use std::{
        net::{TcpListener, TcpStream},
        time::Duration,
    };
    let policy = test_tcp_policy();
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
        .establish_on_carrier(local, endpoint, &mut carrier, policy, [3; 32], [4; 32])
        .unwrap();
    assert_eq!(channel.endpoint(), endpoint);
    peer.join().unwrap();
}

pub(super) fn check_tcp_ticket_custody(
    mut owner: StdHost,
    biography: (Body, Body),
    wake: &Wake,
    plan: &BodyPlan,
    samples: &[MonotonicInstant; 2],
    source: (&mut StdHost, &mut crate::PreparedMemberFragments),
    sink: (&mut StdHost, &mut crate::PreparedMemberFragments),
) {
    use crate::{
        body_clock_line::ProtectedTcpFrameCarrier,
        remote_cord_sessions::{member::PreparedMemberCord, MemberCordEvent},
        SelectedMemberTcpConnection,
    };
    use std::{
        net::{TcpListener, TcpStream},
        time::Duration,
    };

    let (source_host, source_ticket) = source;
    let (sink_host, sink_ticket) = sink;
    let source_receipt = &source_ticket.receipt().fragments[0];
    let sink_receipt = &sink_ticket.receipt().fragments[0];
    let local = source_ticket.fragment(&source_receipt.fragment_id).unwrap();
    let endpoint = local.sessions().iter().next().unwrap().endpoint;
    let local_play = source_receipt.play.clone();
    let source_fragment = &source_receipt.fragment_id;
    let play = source_ticket.receipt().global_play.clone();
    let part = |id| {
        plan.plots[0]
            .plan
            .fragments
            .iter()
            .find(|fragment| &fragment.fragment_id == id)
            .unwrap()
    };
    let connection = &part(source_fragment).connections[0].connection_id;
    let mut foreign = sink_receipt.clone();
    foreign.play.boot_id = "boot/foreign-cord".into();
    assert!(PreparedMemberCord::prepare_from_receipts(
        wake,
        plan,
        &play,
        source_receipt,
        &foreign,
        connection,
        "transport/retained-tcp-fixture".into(),
    )
    .is_err());
    let cord = PreparedMemberCord::prepare_from_receipts(
        wake,
        plan,
        &play,
        source_receipt,
        sink_receipt,
        connection,
        "transport/retained-tcp-fixture".into(),
    )
    .unwrap();
    let source_fragment = source_fragment.clone();
    let sink_fragment = sink_receipt.fragment_id.clone();
    #[cfg(not(unix))]
    let sink_play = sink_receipt.play.clone();
    let sink_endpoint = sink_ticket
        .fragment(&sink_fragment)
        .unwrap()
        .sessions()
        .iter()
        .next()
        .unwrap()
        .endpoint;
    let sink_cord = PreparedMemberCord::prepare_from_receipts(
        wake,
        plan,
        &play,
        source_receipt,
        sink_receipt,
        connection,
        "transport/retained-tcp-fixture".into(),
    )
    .unwrap();
    let sink_binding = sink_cord.attachment().link_binding_id.clone();
    let sink_instance = sink_cord.attachment().base_instance_id.clone();
    let source_binding = cord.attachment().link_binding_id.clone();
    let source_instance = cord.attachment().base_instance_id.clone();
    let refused_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let refused_stream = TcpStream::connect(refused_listener.local_addr().unwrap()).unwrap();
    let refused_cord = PreparedMemberCord::prepare_from_receipts(
        wake,
        plan,
        &play,
        source_receipt,
        sink_receipt,
        connection,
        "transport/retained-tcp-fixture".into(),
    )
    .unwrap();
    assert!(source_host
        .retain_member_tcp_cord(
            source_ticket,
            &source_fragment,
            refused_cord,
            SelectedMemberTcpConnection {
                endpoint,
                binding_id: source_binding.clone(),
                base_instance_id: "base/foreign-instance".into(),
                carrier: ProtectedTcpFrameCarrier::new(refused_stream, Duration::from_secs(2)),
                policy: test_tcp_policy(),
                preshared_key: [3; 32],
                ephemeral_private_key: [4; 32],
            },
        )
        .unwrap_err()
        .contains("planned Cord attachment"));
    let policy = test_tcp_policy();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let tcp = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (sink_tcp, _) = listener.accept().unwrap();
    let timeout = Duration::from_secs(2);
    assert!(source_ticket.require_planned_cord_coverage().is_err());
    assert!(sink_ticket.require_planned_cord_coverage().is_err());
    std::thread::scope(|scope| {
        let sink_host = &mut *sink_host;
        let sink_ticket = &mut *sink_ticket;
        let peer = scope.spawn(move || {
            sink_host
                .retain_member_tcp_cord(
                    sink_ticket,
                    &sink_fragment,
                    sink_cord,
                    SelectedMemberTcpConnection {
                        endpoint: sink_endpoint,
                        binding_id: sink_binding,
                        base_instance_id: sink_instance,
                        carrier: ProtectedTcpFrameCarrier::new(sink_tcp, timeout),
                        policy,
                        preshared_key: [3; 32],
                        ephemeral_private_key: [5; 32],
                    },
                )
                .unwrap();
        });
        source_host
            .retain_member_tcp_cord(
                source_ticket,
                &source_fragment,
                cord,
                SelectedMemberTcpConnection {
                    endpoint,
                    binding_id: source_binding,
                    base_instance_id: source_instance,
                    carrier: ProtectedTcpFrameCarrier::new(tcp, timeout),
                    policy,
                    preshared_key: [3; 32],
                    ephemeral_private_key: [4; 32],
                },
            )
            .unwrap();
        peer.join().unwrap();
    });
    sink_ticket.require_planned_cord_coverage().unwrap();
    source_ticket.require_planned_cord_coverage().unwrap();
    let (started_play, started_wake) = owner
        .acknowledge_member_fragment_preparations(
            wake,
            plan,
            &[
                (source_host.advertisement(), source_ticket.receipt()),
                (sink_host.advertisement(), sink_ticket.receipt()),
            ],
        )
        .unwrap();
    assert_eq!(started_play, play);
    let (body, awake) = biography;
    let membership = BodyMembership::new(body.body_id.clone()).unwrap();
    let mut history = BodyBiographyEvidence::born(body, membership, "tick".into()).unwrap();
    let sequence = history.records.last().unwrap().sequence + 1;
    history.append_wake(awake, started_wake, sequence).unwrap();
    let startup =
        crate::body_execution::CommittedBodyStartup::from_retained(&history, plan, &play).unwrap();
    let mut active = source_host
        .commit_member_fragment_preparation(source_ticket, plan, &startup)
        .unwrap();
    let mut sink_active = sink_host
        .commit_member_fragment_preparation(sink_ticket, plan, &startup)
        .unwrap();
    let mut cord = active.activate_tcp_cord(&local_play, endpoint).unwrap();
    assert!(active.activate_tcp_cord(&local_play, endpoint).is_err());
    #[cfg(unix)]
    {
        assert!(cord.poll_receive(&mut sink_active, 2000).is_err());
        assert!(cord.poll_receive(&mut active, 2000).unwrap().is_none());
    }
    assert!(cord.advance_startup(&mut active).unwrap());
    assert!(!cord.advance_startup(&mut active).unwrap());
    #[cfg(unix)]
    {
        assert!(active.advance_retained_tcp_startup(2000).is_err());
        assert!(!sink_active.advance_retained_tcp_startup(2000).unwrap());
        assert_eq!(
            cord.receive(&mut active, 2000).unwrap(),
            MemberCordEvent::Hello
        );
        assert!(cord.advance_startup(&mut active).unwrap());
        assert!(sink_active.advance_retained_tcp_startup(2000).unwrap());
        assert!(sink_active.advance_retained_tcp_startup(2000).unwrap());
        assert_eq!(
            cord.receive(&mut active, 2000).unwrap(),
            MemberCordEvent::Ready
        );
        assert!(!cord.advance_startup(&mut active).unwrap());
    }
    #[cfg(not(unix))]
    let mut sink_cord = {
        let mut sink_cord = sink_active
            .activate_tcp_cord(&sink_play, sink_endpoint)
            .unwrap();
        assert_eq!(
            sink_cord.receive(&mut sink_active, 2000).unwrap(),
            MemberCordEvent::Hello
        );
        assert!(sink_cord.advance_startup(&mut sink_active).unwrap());
        assert_eq!(
            cord.receive(&mut active, 2000).unwrap(),
            MemberCordEvent::Hello
        );
        assert!(cord.advance_startup(&mut active).unwrap());
        assert!(sink_cord.advance_startup(&mut sink_active).unwrap());
        assert_eq!(
            sink_cord.receive(&mut sink_active, 2000).unwrap(),
            MemberCordEvent::Ready
        );
        assert_eq!(
            cord.receive(&mut active, 2000).unwrap(),
            MemberCordEvent::Ready
        );
        assert!(!cord.advance_startup(&mut active).unwrap());
        assert!(!sink_cord.advance_startup(&mut sink_active).unwrap());
        sink_cord
    };
    assert!(active
        .advance_member_kernel(
            sink_host,
            &local_play,
            &mut FixedClock(samples[0].clone()),
            &crate::RunControl::default(),
        )
        .is_err());
    assert!(sink_host
        .release_completed_member_fragments(&mut sink_active)
        .is_err());
    assert_eq!(sink_active.len(), 1);
    super::member_transfer::check_committed_tick(
        (source_host, &mut active, &mut cord),
        &mut sink_active,
        #[cfg(not(unix))]
        &mut sink_cord,
        samples,
    );
    #[cfg(not(unix))]
    drop(sink_cord);
    drop(cord);
    assert!(sink_host
        .release_committed_member_fragments(&mut active)
        .is_err());
    assert_eq!(active.len(), 1);
    source_host
        .release_committed_member_fragments(&mut active)
        .unwrap();
    #[cfg(unix)]
    sink_host
        .release_completed_member_fragments(&mut sink_active)
        .unwrap();
    #[cfg(not(unix))]
    sink_host
        .release_committed_member_fragments(&mut sink_active)
        .unwrap();
    assert!(active.is_empty() && sink_active.is_empty());
}

fn test_tcp_policy() -> conduit_protected_line::ProtectedSessionPolicy {
    use conduit_protected_line::{ProtectedSessionPolicy, SessionLimits};
    ProtectedSessionPolicy {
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
    }
}
