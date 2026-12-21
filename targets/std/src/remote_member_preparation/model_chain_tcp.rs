//! Test-only loopback carrier. Both endpoints use the prepared member Cord.
use super::*;
use crate::{
    body_clock_line::ProtectedTcpFrameCarrier,
    remote_cord_sessions::{
        member::{PreparedMemberCord, ProtectedMemberCord},
        MemberCordEvent, MemberCordWorkspace,
    },
};
use conduit_protected_line::{ProtectedSessionPolicy, SessionLimits};
use conduit_wire::SessionMessage;
use std::{
    net::{TcpListener, TcpStream},
    time::Duration,
};

pub(super) struct Peer {
    cord: ProtectedMemberCord,
    workspace: MemberCordWorkspace,
    carrier: ProtectedTcpFrameCarrier<TcpStream>,
}

pub(super) fn connect(
    hosts: &[StdHost],
    tickets: &mut [PreparedMemberFragments],
    wake: &Wake,
    plan: &BodyPlan,
) -> [Peer; 2] {
    let policy = ProtectedSessionPolicy {
        traffic: SessionLimits {
            maximum_payload_bytes: super::CORD_BYTES + 4096,
            maximum_frames_per_direction: 32,
            maximum_bytes_per_direction: 16 * 1024 * 1024,
        },
        maximum_simultaneous_sessions: 1,
        maximum_pending_frames_per_session: 1,
        handshake_work_units: 2,
        handshake_timeout_millis: 5000,
        idle_timeout_millis: 5000,
    };
    let (left, right) = tickets.split_at_mut(2);
    let [source, sink] = [&mut left[1], &mut right[0]];
    let a = &source.receipt().fragments[0];
    let b = &sink.receipt().fragments[0];
    let from = source.fragment(&a.fragment_id).unwrap();
    let to = sink.fragment(&b.fragment_id).unwrap();
    let out = from
        .sessions()
        .iter()
        .find(|s| s.direction == RemoteCordDirection::Egress)
        .unwrap();
    let input = to
        .sessions()
        .iter()
        .find(|s| s.direction == RemoteCordDirection::Ingress)
        .unwrap();
    assert_eq!(out.binding(), input.binding());
    let prepare = || {
        PreparedMemberCord::prepare_from_receipts(
            wake,
            plan,
            &source.receipt().global_play,
            a,
            b,
            &out.binding().connection_id,
            "test/model-chain-loopback".into(),
        )
        .unwrap()
    };
    let sender = prepare();
    let receiver = prepare();
    let send_workspace = hosts[1]
        .prepare_member_cord_workspace(&sender, policy.traffic)
        .unwrap();
    let receive_workspace = hosts[2]
        .prepare_member_cord_workspace(&receiver, policy.traffic)
        .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let tcp = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (peer, _) = listener.accept().unwrap();
    let timeout = Duration::from_secs(5);
    let inbound = input.endpoint;
    let outbound = out.endpoint;
    // Deterministic keys are isolated to this single loopback fixture.
    std::thread::scope(|scope| {
        let other = scope.spawn(move || {
            let mut carrier = ProtectedTcpFrameCarrier::new(peer, timeout);
            let local = sink
                .fragment(&sink.receipt().fragments[0].fragment_id)
                .unwrap();
            let cord = receiver
                .establish_on_carrier(local, inbound, &mut carrier, policy, [3; 32], [5; 32])
                .unwrap();
            Peer {
                cord,
                workspace: receive_workspace,
                carrier,
            }
        });
        let mut carrier = ProtectedTcpFrameCarrier::new(tcp, timeout);
        let cord = sender
            .establish_on_carrier(from, outbound, &mut carrier, policy, [3; 32], [4; 32])
            .unwrap();
        [
            Peer {
                cord,
                workspace: send_workspace,
                carrier,
            },
            other.join().unwrap(),
        ]
    })
}

impl Peer {
    fn send(&mut self, local: &mut AdmittedRemoteFragment, message: Option<SessionMessage<'_>>) {
        self.cord
            .send_via(local, &mut self.workspace, &mut self.carrier, message)
            .unwrap();
    }
    fn receive(&mut self, local: &mut AdmittedRemoteFragment) -> MemberCordEvent {
        self.cord
            .receive_and_apply_via(local, &mut self.workspace, &mut self.carrier, 5000)
            .unwrap()
    }
}
pub(super) fn activate(
    [out, input]: &mut [Peer; 2],
    left: &mut AdmittedRemoteFragment,
    right: &mut AdmittedRemoteFragment,
) {
    for (message, event) in [
        (None, MemberCordEvent::Hello),
        (Some(SessionMessage::Ready), MemberCordEvent::Ready),
    ] {
        out.send(left, message);
        assert_eq!(input.receive(right), event);
        input.send(right, message);
        assert_eq!(out.receive(left), event);
    }
}
pub(super) fn transfer(
    [out, input]: &mut [Peer; 2],
    left: &mut AdmittedRemoteFragment,
    right: &mut AdmittedRemoteFragment,
    sequence: u64,
) {
    assert!(out
        .cord
        .send_next_via(left, &mut out.workspace, &mut out.carrier)
        .unwrap());
    assert_eq!(
        input.receive(right),
        MemberCordEvent::Ingress(conduit_kernel::scheduler::RemoteIngressOutcome::Accepted {
            sequence
        })
    );
    input.send(right, Some(SessionMessage::Accepted { sequence }));
    assert_eq!(out.receive(left), MemberCordEvent::Accepted { sequence });
    input.send(right, Some(SessionMessage::Delivered { sequence }));
    assert_eq!(out.receive(left), MemberCordEvent::Delivered { sequence });
    assert!(left
        .next_egress_identity(out.cord.endpoint())
        .unwrap()
        .is_none());
}

pub(super) fn cancel(
    [out, input]: &mut [Peer; 2],
    left: &mut AdmittedRemoteFragment,
    right: &mut AdmittedRemoteFragment,
) {
    input.send(right, Some(SessionMessage::Cancelled { code: 9 }));
    assert_eq!(out.receive(left), MemberCordEvent::Cancelled { code: 9 });
}
