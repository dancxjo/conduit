use super::*;

fn pending_back(human: Option<ValueRef>) -> BodyChatPromptBack {
    BodyChatPromptBack {
        maximum_message_bytes: 64,
        committed_turn: false,
        pending: Some((RequestId(3), if human.is_some() { 0 } else { 1 })),
        next_request: 4,
        context_ready: true,
        queued_human: human,
        forwarded_human: false,
        closed: [false; 3],
    }
}

#[test]
fn first_message_waits_for_acknowledged_body_context() {
    let human = ValueRef {
        slot: 1,
        generation: 1,
        byte_len: 9,
    };
    let context = ValueRef {
        slot: 2,
        generation: 1,
        byte_len: 64,
    };
    let input = StepInputBytes::test_frame([None; 3], None);
    let mut back = pending_back(None);
    back.pending = None;
    back.context_ready = false;

    let mut early = StepIo::test_frame([Some(human), None, None], [false; 3], [None; 3], None, 8);
    assert_eq!(back.step(&mut early, &input), StepOutcome::Await);
    assert!(!early.test_consumed(PortId(0)));
    assert!(early.test_host_request().is_none());

    let mut both = StepIo::test_frame(
        [Some(human), None, Some(context)],
        [false; 3],
        [None; 3],
        None,
        8,
    );
    assert_eq!(back.step(&mut both, &input), StepOutcome::Progress);
    assert_eq!(both.test_host_request().unwrap().1, INPUT_HOST_CALLS[2]);
    assert!(!both.test_consumed(PortId(0)));

    let context_ack = Some((
        RequestId(4),
        conduit_kernel::HostCallOutcome {
            disposition: HostCallDisposition::Completed,
            output: None,
            failure: None,
        },
    ));
    let mut acknowledged = StepIo::test_frame(
        [Some(human), None, None],
        [false; 3],
        [None; 3],
        context_ack,
        8,
    );
    assert_eq!(back.step(&mut acknowledged, &input), StepOutcome::Progress);
    assert!(!acknowledged.test_consumed(PortId(0)));

    let mut message = StepIo::test_frame([Some(human), None, None], [false; 3], [None; 3], None, 8);
    assert_eq!(back.step(&mut message, &input), StepOutcome::Progress);
    assert_eq!(message.test_host_request().unwrap().1, INPUT_HOST_CALLS[0]);
    assert!(message.test_consumed(PortId(0)));
}

#[test]
fn model_request_and_human_message_wait_for_both_complete_outputs() {
    let human = ValueRef {
        slot: 1,
        generation: 1,
        byte_len: 9,
    };
    let prompt = ValueRef {
        slot: 2,
        generation: 1,
        byte_len: 42,
    };
    let completion = Some((
        RequestId(3),
        conduit_kernel::HostCallOutcome {
            disposition: HostCallDisposition::Completed,
            output: Some(BoundedValueRef::new(prompt, 42).unwrap()),
            failure: None,
        },
    ));
    let input = StepInputBytes::test_frame([None; 3], None);
    let mut back = pending_back(Some(human));
    for credits in [[Some(41), Some(9), None], [Some(42), Some(8), None]] {
        let mut io = StepIo::test_frame([None; 3], [false; 3], credits, completion, 8);
        assert_eq!(back.step(&mut io, &input), StepOutcome::Await);
        assert_eq!(io.test_output(PortId(0)), None);
        assert_eq!(io.test_output(PortId(1)), None);
        assert_eq!(back.queued_human, Some(human));
    }
    let mut io = StepIo::test_frame(
        [None; 3],
        [false; 3],
        [Some(42), Some(9), None],
        completion,
        8,
    );
    assert_eq!(back.step(&mut io, &input), StepOutcome::Progress);
    assert_eq!(io.test_output(PortId(0)), Some(prompt));
    assert_eq!(io.test_output(PortId(1)), Some(human));
    assert!(back.pending.is_none());
    // During commit the scheduler asks whether the completed call's
    // input reference transfers to the outgoing human message.
    assert!(StepBack::<3>::retains_host_call_input(
        &back,
        RequestId(3),
        human
    ));
    StepBack::<3>::step_committed(&mut back);
    assert!(!StepBack::<3>::retains_host_call_input(
        &back,
        RequestId(3),
        human
    ));
}

#[test]
fn response_waits_for_completion_and_sufficient_byte_credit() {
    let reply = ValueRef {
        slot: 1,
        generation: 1,
        byte_len: 12,
    };
    let mut back = pending_back(None);
    let input = StepInputBytes::test_frame([None; 3], None);
    let mut waiting = StepIo::test_frame([Some(reply), None, None], [false; 3], [None; 3], None, 8);
    assert_eq!(back.step(&mut waiting, &input), StepOutcome::Await);
    assert!(!waiting.test_consumed(PortId(0)));
    assert!(waiting.test_host_request().is_none());
    let completion = Some((
        RequestId(3),
        conduit_kernel::HostCallOutcome {
            disposition: HostCallDisposition::Completed,
            output: Some(BoundedValueRef::new(reply, 12).unwrap()),
            failure: None,
        },
    ));
    for (bytes, expected) in [(11, StepOutcome::Await), (12, StepOutcome::Progress)] {
        let mut io = StepIo::test_frame(
            [None; 3],
            [false; 3],
            [None, None, Some(bytes)],
            completion,
            8,
        );
        assert_eq!(back.step(&mut io, &input), expected);
        assert_eq!(io.test_output(PortId(2)), (bytes == 12).then_some(reply));
    }
}

#[test]
fn committed_history_acknowledgement_needs_no_output_and_releases_next_turn() {
    let mut back = pending_back(None);
    back.committed_turn = true;
    let input = StepInputBytes::test_frame([None; 3], None);
    let completion = Some((
        RequestId(3),
        conduit_kernel::HostCallOutcome {
            disposition: HostCallDisposition::Completed,
            output: None,
            failure: None,
        },
    ));
    let human = ValueRef {
        slot: 2,
        generation: 1,
        byte_len: 9,
    };
    let mut ack = StepIo::test_frame(
        [Some(human), None, None],
        [false; 3],
        [None; 3],
        completion,
        8,
    );
    assert_eq!(back.step(&mut ack, &input), StepOutcome::Progress);
    assert!(back.pending.is_none());
    assert!(!ack.test_consumed(PortId(0)));
    for port in 0..3 {
        assert_eq!(ack.test_output(PortId(port)), None);
    }
    let mut next = StepIo::test_frame([Some(human), None, None], [false; 3], [None; 3], None, 8);
    assert_eq!(back.step(&mut next, &input), StepOutcome::Progress);
    assert_eq!(next.test_host_request().unwrap().1, INPUT_HOST_CALLS[0]);
}

#[test]
fn prompt_completion_shape_is_specific_to_port_and_variant() {
    let input = StepInputBytes::test_frame([None; 3], None);
    let value = ValueRef {
        slot: 2,
        generation: 1,
        byte_len: 9,
    };
    for (committed, port, unexpected_output) in [
        (false, 1, false),
        (true, 0, false),
        (false, 0, false),
        (true, 1, true),
        (true, 2, true),
        (false, 2, true),
    ] {
        let mut back = pending_back((port == 0).then_some(value));
        back.committed_turn = committed;
        back.pending = Some((RequestId(3), port));
        let completion = Some((
            RequestId(3),
            conduit_kernel::HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output: unexpected_output.then(|| BoundedValueRef::new(value, 9).unwrap()),
                failure: None,
            },
        ));
        let mut io = StepIo::test_frame([None; 3], [false; 3], [Some(64); 3], completion, 8);
        assert_eq!(
            back.step(&mut io, &input),
            step_fail(FailureCode::HostCallFailed, 3)
        );
    }
}
