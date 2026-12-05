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
    use conduit_protected_line::{
        establish_protected_session, ProtectedSessionPolicy, Role, SessionLimits,
    };
    use std::{
        net::{TcpListener, TcpStream},
        time::Duration,
    };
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
        .establish_on_carrier(local, endpoint, &mut carrier, policy, [3; 32], [4; 32])
        .unwrap();
    assert_eq!(channel.endpoint(), endpoint);
    peer.join().unwrap();
}
