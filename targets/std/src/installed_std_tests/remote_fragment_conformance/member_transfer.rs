//! Transfer one qualified Tick between the original committed member runtimes.
use super::FixedClock;
use crate::{
    remote_cord_sessions::{CommittedTcpMemberCord, MemberCordEvent},
    CommittedMemberFragments,
};
use conduit_core::MonotonicInstant;
use conduit_kernel::{
    scheduler::{RemoteIngressOutcome, SchedulerStatus},
    HostCallDisposition, HostCallOutcome,
};

const DEADLINE_MILLIS: u32 = 2_000;

pub(super) fn check_committed_tick(
    (source, source_cord): (&mut CommittedMemberFragments, &mut CommittedTcpMemberCord),
    (sink, sink_cord): (&mut CommittedMemberFragments, &mut CommittedTcpMemberCord),
    samples: &[MonotonicInstant; 2],
) {
    let mut source_clock = FixedClock(samples[0].clone());
    let mut offered = false;
    for _ in 0..16 {
        if let Some(request) = source[0].next_host_request() {
            let view = source[0].host_request_view(request).unwrap();
            assert_eq!(
                view.contract_id,
                &conduit_core::wait_host_call_requirement().contract_id
            );
            source[0]
                .complete_host_call(
                    request,
                    HostCallOutcome {
                        disposition: HostCallDisposition::Completed,
                        output: None,
                        failure: None,
                    },
                )
                .unwrap();
        }
        source[0].step_with_body_time(&mut source_clock).unwrap();
        if source_cord.send_next(source).unwrap() {
            offered = true;
            break;
        }
    }
    assert!(offered);
    assert!(!source_cord.advance_input_terminal(source).unwrap());
    assert!(!source_cord.send_next(source).unwrap());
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

    assert!(sink_cord.advance_delivery(sink).unwrap());
    assert!(!sink_cord.advance_delivery(sink).unwrap());
    assert_eq!(
        source_cord.receive(source, DEADLINE_MILLIS).unwrap(),
        MemberCordEvent::Delivered { sequence: 0 }
    );
    assert!(!source_cord.send_next(source).unwrap());
    assert!((0..8).any(|_| {
        source[0].step_with_body_time(&mut source_clock).unwrap();
        source_cord.advance_input_terminal(source).unwrap()
    }));
    assert!(!source_cord.advance_input_terminal(source).unwrap());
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
}
