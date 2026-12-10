use super::*;

#[test]
fn waits_for_every_connected_input_and_needs_no_unconnected_response() {
    let mut back = BodyChatPromptBack {
        pending: None,
        next_request: 0,
        queued_human: None,
        routed_outputs: [true, false, false],
        context_ready: true,
        calls: [HostCallId(0), HostCallId(1), HostCallId(2)],
        closed: [false; 3],
        finite_inputs: Some([true, false, true]),
    };
    let bytes = StepInputBytes::test_frame([None; 3], None);
    let mut message_end = StepIo::test_frame([None; 3], [true, false, false], [None; 3], None, 4);
    assert_eq!(back.step(&mut message_end, &bytes), StepOutcome::Progress);
    assert!(message_end.test_consumed_closed(PortId(0)));

    let mut context_end = StepIo::test_frame([None; 3], [false, false, true], [None; 3], None, 4);
    assert_eq!(back.step(&mut context_end, &bytes), StepOutcome::Complete);
    assert!(context_end.test_consumed_closed(PortId(2)));
}
