//! Transfer one qualified Tick between the original committed member runtimes.
use super::FixedClock;
#[cfg(unix)]
use crate::remote_cord_sessions::MemberTcpDataTurn;
use crate::{
    remote_cord_sessions::{CommittedTcpMemberCord, MemberCordEvent},
    CommittedMemberFragments, MemberKernelTurn, RunControl, StdHost, TimerAdapter,
};
use conduit_core::MonotonicInstant;
use conduit_kernel::{
    scheduler::{RemoteIngressOutcome, SchedulerStatus},
    HostCallDisposition, HostCallOutcome, KernelEventKind, SignQuery,
};

const DEADLINE_MILLIS: u32 = 2_000;

struct MemberTimer {
    basis: FixedClock,
    millis: u64,
}

impl TimerAdapter for MemberTimer {
    fn wait(&mut self, _: std::time::Duration) {
        panic!("member deadline polling must never sleep");
    }

    fn monotonic_now_ms(&mut self) -> Option<u64> {
        self.basis.0.ticks().checked_add(self.millis)
    }

    fn monotonic_ticks_on(&mut self, basis: &conduit_core::MonotonicClockIdentity) -> Option<u64> {
        self.basis
            .monotonic_ticks_on(basis)?
            .checked_add(self.millis)
    }
}

pub(super) fn check_committed_tick(
    (source_host, source, source_cord): (
        &mut StdHost,
        &mut CommittedMemberFragments,
        &mut CommittedTcpMemberCord,
    ),
    sink: &mut CommittedMemberFragments,
    #[cfg(not(unix))] sink_cord: &mut CommittedTcpMemberCord,
    samples: &[MonotonicInstant; 2],
) {
    #[cfg(unix)]
    let sink_turn = {
        let sink_play = sink[0].identity().clone();
        let endpoint = sink[0].sessions().iter().next().unwrap().endpoint;
        move |sink: &mut CommittedMemberFragments| {
            sink.advance_retained_tcp_data(&sink_play, endpoint, DEADLINE_MILLIS)
                .unwrap()
        }
    };
    let mut source_clock = MemberTimer {
        basis: FixedClock(samples[0].clone()),
        millis: 0,
    };
    let play = source[0].identity().clone();
    let control = RunControl::default();
    let mut offered = false;
    for _ in 0..16 {
        let turn = source
            .advance_member_kernel(source_host, &play, &mut source_clock, &control)
            .unwrap();
        if turn == MemberKernelTurn::HostWork && source_clock.millis == 0 {
            source_clock.millis = 6;
            assert_eq!(
                source
                    .advance_member_kernel(source_host, &play, &mut source_clock, &control)
                    .unwrap(),
                MemberKernelTurn::Scheduler(SchedulerStatus::Idle)
            );
            source_clock.millis = 7;
            assert_eq!(
                source
                    .advance_member_kernel(source_host, &play, &mut source_clock, &control)
                    .unwrap(),
                MemberKernelTurn::HostWork
            );
        }
        if source_cord.send_next(source).unwrap() {
            offered = true;
            break;
        }
    }
    assert!(offered);
    assert_eq!(source_clock.millis, 7);
    assert!(!source_cord.advance_input_terminal(source).unwrap());
    assert!(!source_cord.send_next(source).unwrap());
    #[cfg(unix)]
    assert_eq!(
        sink_turn(sink),
        MemberTcpDataTurn::Received(MemberCordEvent::Ingress(RemoteIngressOutcome::Accepted {
            sequence: 0
        }))
    );
    #[cfg(not(unix))]
    assert_eq!(
        sink_cord
            .receive_and_report_ingress(sink, DEADLINE_MILLIS)
            .unwrap(),
        MemberCordEvent::Ingress(RemoteIngressOutcome::Accepted { sequence: 0 })
    );
    assert_eq!(
        source_cord.receive(source, DEADLINE_MILLIS).unwrap(),
        MemberCordEvent::Accepted { sequence: 0 }
    );
    assert!(!source_cord.send_next(source).unwrap());

    #[cfg(unix)]
    assert_eq!(sink_turn(sink), MemberTcpDataTurn::Idle);
    #[cfg(not(unix))]
    assert!(!sink_cord.advance_delivery(sink).unwrap());
    let mut sink_clock = FixedClock(samples[1].clone());
    let request = (0..8)
        .find_map(|_| {
            sink[0].step_with_body_time(&mut sink_clock).unwrap();
            sink[0].next_host_request()
        })
        .expect("the selected observer consumes the transferred Tick");
    let view = sink[0].host_request_view(request).unwrap();
    assert_eq!(conduit_time::decode_tick(view.input).unwrap(), 0);
    sink[0]
        .complete_host_call(
            request,
            HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output: None,
                failure: None,
            },
        )
        .unwrap();

    #[cfg(unix)]
    {
        assert_eq!(sink_turn(sink), MemberTcpDataTurn::Delivered);
        assert_eq!(sink_turn(sink), MemberTcpDataTurn::Idle);
    }
    #[cfg(not(unix))]
    {
        assert!(sink_cord.advance_delivery(sink).unwrap());
        assert!(!sink_cord.advance_delivery(sink).unwrap());
    }
    // Sending the acknowledgement cannot retire the peer's pending evidence.
    let pending = source[0].runtime().kernel_signs();
    let accepted = pending
        .events()
        .find(|event| event.kind == KernelEventKind::RemoteValueAccepted)
        .unwrap();
    let transfer = pending.remote_identity(accepted.sequence).unwrap();
    assert_eq!(transfer.sequence, 0);
    assert!(pending.retention_gap().is_none());
    assert_eq!(
        source_cord.receive(source, DEADLINE_MILLIS).unwrap(),
        MemberCordEvent::Delivered { sequence: 0 }
    );
    {
        let confirmed = source[0].runtime().kernel_signs();
        // The terminal Sign can share the last payload's lifecycle identity.
        let mut remaining = confirmed
            .events()
            .filter(|event| confirmed.remote_identity(event.sequence) == Some(transfer))
            .map(|event| event.kind);
        assert_eq!(remaining.next(), Some(KernelEventKind::RemoteOutputClosed));
        assert_eq!(remaining.next(), None);
        assert!(confirmed.retention_gap().is_some());
    }
    assert!(!source_cord.send_next(source).unwrap());
    assert!((0..8).any(|_| {
        source
            .advance_member_kernel(source_host, &play, &mut source_clock, &control)
            .unwrap();
        source_cord.advance_input_terminal(source).unwrap()
    }));
    assert!(!source_cord.advance_input_terminal(source).unwrap());
    #[cfg(unix)]
    assert_eq!(
        sink_turn(sink),
        MemberTcpDataTurn::Received(MemberCordEvent::InputClosed { final_sequence: 1 })
    );
    #[cfg(not(unix))]
    assert_eq!(
        sink_cord.receive(sink, DEADLINE_MILLIS).unwrap(),
        MemberCordEvent::InputClosed { final_sequence: 1 }
    );
    assert!((0..8).any(|_| {
        matches!(
            sink[0].step_with_body_time(&mut sink_clock).unwrap(),
            SchedulerStatus::Drained
        )
    }));
    assert!(source_cord.advance_completed_terminal(source).unwrap());
    assert!(!source_cord.advance_completed_terminal(source).unwrap());
    let completed = MemberCordEvent::Terminal {
        disposition: conduit_wire::SessionTerminalDisposition::Completed,
        final_sequence: 1,
    };
    #[cfg(unix)]
    {
        assert_eq!(sink_turn(sink), MemberTcpDataTurn::Received(completed));
        assert_eq!(sink_turn(sink), MemberTcpDataTurn::CompletedTerminal);
        assert_eq!(sink_turn(sink), MemberTcpDataTurn::Idle);
    }
    #[cfg(not(unix))]
    {
        assert_eq!(sink_cord.receive(sink, DEADLINE_MILLIS).unwrap(), completed);
        assert!(sink_cord.advance_completed_terminal(sink).unwrap());
        assert!(!sink_cord.advance_completed_terminal(sink).unwrap());
    }
    assert_eq!(
        source_cord.receive(source, DEADLINE_MILLIS).unwrap(),
        completed
    );
    assert!(source[0]
        .sessions()
        .iter()
        .all(|session| session.machine().is_terminal()));
    assert!(sink[0]
        .sessions()
        .iter()
        .all(|session| session.machine().is_terminal()));
}
