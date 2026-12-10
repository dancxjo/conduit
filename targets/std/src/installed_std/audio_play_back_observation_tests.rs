use super::*;
use conduit_kernel::HostCallOutcome;

#[test]
fn observed_reply_completion_waits_without_consuming_or_reissuing_drain() {
    let bytes = conduit_audio::REPLY_PLAYBACK_COMPLETION_BYTES as u32;
    let value = ValueRef {
        slot: 2,
        generation: 1,
        byte_len: bytes,
    };
    let request = RequestId(7);
    let mut back = AudioPlayBack {
        work: None,
        pending: Some(request),
        next_request: 8,
        drain_marker: value,
        maximum_input_bytes: 9,
        reply: true,
        observed: true,
        draining: false,
        closed: false,
    };
    let completion = Some((
        request,
        HostCallOutcome {
            disposition: HostCallDisposition::Completed,
            output: Some(BoundedValueRef::new(value, bytes).unwrap()),
            failure: None,
        },
    ));
    let input_bytes = StepInputBytes::test_frame([None; 1], None);
    let mut blocked = StepIo::test_frame([None; 1], [false], [None], completion, 8);
    assert_eq!(back.step(&mut blocked, &input_bytes), StepOutcome::Await);
    assert!(!blocked.test_host_completion_consumed());
    assert_eq!(blocked.test_host_request(), None);
    assert_eq!(back.pending, Some(request));

    let mut ready = StepIo::test_frame([None; 1], [false], [Some(bytes)], completion, 8);
    assert_eq!(back.step(&mut ready, &input_bytes), StepOutcome::Progress);
    assert!(ready.test_host_completion_consumed());
    assert_eq!(ready.test_output(PortId(0)), Some(value));
    assert_eq!(ready.test_host_request(), None);
    assert_eq!(back.pending, None);
}
