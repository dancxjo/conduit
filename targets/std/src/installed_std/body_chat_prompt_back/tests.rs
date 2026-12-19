use super::*;
use conduit_body::{
    Body, BodyConversationContext, BodyConversationContextBasis, BodyConversationHost,
};
use conduit_core::{CheckedPlotId, HostId, SignId, SourceDocumentId};

fn context() -> Vec<u8> {
    let body = Body::born(
        SourceDocumentId::from("source/body-chat"),
        CheckedPlotId::from("checked/body-chat"),
        1,
        SignId::from("sign/born"),
    )
    .unwrap();
    let (_, wake) = body.wake(1, SignId::from("sign/wake")).unwrap();
    conduit_chat::encode_body_conversation_context(&BodyConversationContext {
        schema: "conduit.body/conversation-context-value@2".into(),
        display_name: "Roseau".into(),
        body_id: wake.body_id.clone(),
        wake_id: wake.wake_id.clone(),
        wake_sequence: 1,
        basis: BodyConversationContextBasis {
            body_id: wake.body_id.clone(),
            wake_id: wake.wake_id.clone(),
            wake_sequence: 1,
            revision: 0,
        },
        hosts: vec![BodyConversationHost {
            host_id: HostId::from("Latimer"),
            present: true,
        }],
        active_plots: vec!["Tour".into()],
        current_plan_id: None,
        active_play_id: None,
        lines: vec![],
        recent_sign_ids: vec![],
    })
    .unwrap()
}

#[test]
fn prompt_waits_for_context_and_prior_response_before_requesting_the_next_turn() {
    let text = ValueRef {
        slot: 1,
        generation: 1,
        byte_len: 1,
    };
    let mut back = BodyChatPromptBack {
        pending: None,
        next_request: 0,
        queued_human: None,
        emit_human: false,
        context_ready: false,
        feedback: None,
        awaiting_response: false,
        closed: [false; 3],
    };
    let bytes = StepInputBytes::test_frame([Some(b"x"), None, Some(b"c")], None);
    let mut early = StepIo::test_frame([Some(text), None, None], [false; 3], [None; 3], None, 8);
    assert_eq!(back.step(&mut early, &bytes), StepOutcome::Await);
    assert!(early.test_host_request().is_none());

    let mut both = StepIo::test_frame(
        [Some(text), None, Some(text)],
        [false; 3],
        [None; 3],
        None,
        8,
    );
    assert_eq!(back.step(&mut both, &bytes), StepOutcome::Progress);
    assert_eq!(
        both.test_host_request().map(|(_, call, _)| call),
        Some(HostCallId(2))
    );

    back.pending = None;
    back.context_ready = true;
    back.awaiting_response = true;
    let mut next = StepIo::test_frame([Some(text), None, None], [false; 3], [None; 3], None, 8);
    assert_eq!(back.step(&mut next, &bytes), StepOutcome::Await);
    let mut prior = StepIo::test_frame(
        [Some(text), Some(text), None],
        [false; 3],
        [None; 3],
        None,
        8,
    );
    assert_eq!(back.step(&mut prior, &bytes), StepOutcome::Progress);
    assert_eq!(
        prior.test_host_request().map(|(_, call, _)| call),
        Some(HostCallId(1))
    );
}

#[test]
fn recorded_response_can_finish_without_a_presentation_route() {
    let request = RequestId(1);
    let value = ValueRef {
        slot: 1,
        generation: 1,
        byte_len: 5,
    };
    let completion = conduit_kernel::HostCallOutcome {
        disposition: HostCallDisposition::Completed,
        output: Some(BoundedValueRef::new(value, 5).unwrap()),
        failure: None,
    };
    let mut back = BodyChatPromptBack {
        pending: Some(request),
        next_request: 2,
        queued_human: None,
        emit_human: false,
        context_ready: true,
        awaiting_response: true,
        closed: [false; 3],
        feedback: None,
    };
    let bytes = StepInputBytes::test_frame([None; 3], None);
    let mut blocked = StepIo::test_frame(
        [None; 3],
        [false; 3],
        [None; 3],
        Some((request, completion)),
        8,
    );
    assert_eq!(back.step(&mut blocked, &bytes), StepOutcome::Await);
    assert!(!blocked.test_host_completion_consumed());
    let mut unconnected = StepIo::test_frame(
        [None; 3],
        [false; 3],
        [None; 3],
        Some((request, completion)),
        8,
    )
    .test_without_output(PortId(2));
    assert_eq!(back.step(&mut unconnected, &bytes), StepOutcome::Progress);
    assert!(unconnected.test_host_completion_consumed());
}

#[test]
fn installed_prompt_has_the_same_wire_and_history_without_heap_growth() {
    let mut observed = conduit_chat::decode_body_conversation_context(&context()).unwrap();
    observed.display_name = "Pete \"é\"\u{b}".into();
    let encoded = conduit_chat::encode_body_conversation_context(&observed).unwrap();
    let mut host = BodyChatPromptHost::new();
    let mut reference = conduit_chat::BodyChatPromptState::new(
        &encoded,
        conduit_chat::MAXIMUM_BODY_CHAT_HISTORY_ITEMS,
    )
    .unwrap();
    let probe = crate::allocation_probe::begin();
    host.execute(conduit_std_offers::BODY_CHAT_CONTEXT_OPERATION, &encoded)
        .unwrap();
    assert_eq!(probe.finish(), 0);

    for _ in 0..=conduit_chat::MAXIMUM_BODY_CHAT_HISTORY_ITEMS {
        let query = b"Which Body is this?";
        let reply = "I am Pete Oakesworth.".as_bytes();
        let expected = reference.request(query).unwrap();
        let probe = crate::allocation_probe::begin();
        let actual = host
            .execute(conduit_std_offers::BODY_CHAT_MESSAGE_OPERATION, query)
            .unwrap()
            .unwrap();
        assert_eq!(actual, expected.encoded_request);
        host.execute(conduit_std_offers::BODY_CHAT_RESPONSE_OPERATION, reply)
            .unwrap();
        assert_eq!(probe.finish(), 0);
        reference.record_response(reply).unwrap();
    }
}

#[test]
fn seeded_prompt_discards_only_the_seed_and_serializes_replies() {
    use conduit_kernel::HostCallOutcome;

    let mut back = BodyChatPromptBack {
        pending: None,
        next_request: 0,
        queued_human: None,
        emit_human: false,
        feedback: Some(Feedback::Seed),
        context_ready: false,
        awaiting_response: false,
        closed: [false; 3],
    };
    let value = |slot, byte_len| ValueRef {
        slot,
        generation: 1,
        byte_len,
    };
    let human = value(1, 20);
    let seed = value(2, 0);
    let context = value(3, 96);
    let reply = value(4, 24);
    let request = value(5, 128);
    let step = |back: &mut BodyChatPromptBack, io: &mut StepIo<3>| {
        back.step(io, &StepInputBytes::test_frame([None; 3], None))
    };
    let outputs = [Some(4096), Some(256), Some(256)];

    let mut missing_context =
        StepIo::test_frame([Some(human), None, None], [false; 3], outputs, None, 8);
    assert_eq!(step(&mut back, &mut missing_context), StepOutcome::Await);
    let mut initial_context = StepIo::test_frame(
        [Some(human), Some(seed), Some(context)],
        [false; 3],
        outputs,
        None,
        8,
    );
    assert_eq!(step(&mut back, &mut initial_context), StepOutcome::Progress);
    assert_eq!(
        initial_context.test_host_request().unwrap().1,
        HostCallId(0)
    );

    let completed = |request, output| {
        Some((
            RequestId(request),
            HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output,
                failure: None,
            },
        ))
    };
    let mut context_ready = StepIo::test_frame(
        [Some(human), Some(seed), None],
        [false; 3],
        outputs,
        completed(0, None),
        8,
    );
    assert_eq!(step(&mut back, &mut context_ready), StepOutcome::Progress);
    let mut feed_seed = StepIo::test_frame(
        [Some(human), Some(seed), None],
        [false; 3],
        outputs,
        None,
        8,
    );
    assert_eq!(step(&mut back, &mut feed_seed), StepOutcome::Progress);
    assert!(feed_seed.test_consumed(PortId(1)));
    assert!(feed_seed.test_host_request().is_none());
    assert!(feed_seed.test_output(PortId(2)).is_none());

    let mut first = StepIo::test_frame([Some(human), None, None], [false; 3], outputs, None, 8);
    assert_eq!(step(&mut back, &mut first), StepOutcome::Progress);
    assert_eq!(first.test_host_request().unwrap().1, HostCallId(1));
    let mut first_ready = StepIo::test_frame(
        [None; 3],
        [false; 3],
        outputs,
        completed(1, Some(BoundedValueRef::new(request, 4096).unwrap())),
        8,
    );
    assert_eq!(step(&mut back, &mut first_ready), StepOutcome::Progress);
    assert_eq!(first_ready.test_output(PortId(1)), Some(human));
    assert!(StepBack::<3>::retains_host_call_input(
        &back,
        RequestId(1),
        human
    ));
    StepBack::<3>::step_committed(&mut back);
    assert!(!StepBack::<3>::retains_host_call_input(
        &back,
        RequestId(1),
        human
    ));

    let mut early_next =
        StepIo::test_frame([Some(human), None, None], [false; 3], outputs, None, 8);
    assert_eq!(step(&mut back, &mut early_next), StepOutcome::Await);
    assert!(!early_next.test_consumed(PortId(0)));
    let mut duplicate_seed =
        StepIo::test_frame([None, Some(seed), None], [false; 3], outputs, None, 8);
    assert!(matches!(
        step(&mut back, &mut duplicate_seed),
        StepOutcome::Fail(_)
    ));

    let mut real_reply = StepIo::test_frame(
        [Some(human), Some(reply), None],
        [false; 3],
        outputs,
        None,
        8,
    );
    assert_eq!(step(&mut back, &mut real_reply), StepOutcome::Progress);
    assert_eq!(real_reply.test_host_request().unwrap().1, HostCallId(2));
    assert!(!real_reply.test_consumed(PortId(0)));
    let mut reply_ready = StepIo::test_frame(
        [None; 3],
        [false; 3],
        outputs,
        completed(2, Some(BoundedValueRef::new(reply, 256).unwrap())),
        8,
    );
    assert_eq!(step(&mut back, &mut reply_ready), StepOutcome::Progress);
    assert_eq!(reply_ready.test_output(PortId(2)), Some(reply));
    let mut second = StepIo::test_frame([Some(human), None, None], [false; 3], outputs, None, 8);
    assert_eq!(step(&mut back, &mut second), StepOutcome::Progress);
    assert_eq!(second.test_host_request().unwrap().1, HostCallId(1));
}

#[test]
fn installed_prompt_host_owns_bounded_history_across_stateless_model_requests() {
    let mut host = BodyChatPromptHost::new();
    assert!(host
        .execute(conduit_std_offers::BODY_CHAT_CONTEXT_OPERATION, &context())
        .unwrap()
        .is_none());
    let first = host
        .execute(
            conduit_std_offers::BODY_CHAT_MESSAGE_OPERATION,
            b"What are you doing?",
        )
        .unwrap()
        .unwrap()
        .to_vec();
    assert!(core::str::from_utf8(&first)
        .unwrap()
        .contains("\"active_plots\":1"));
    host.execute(
        conduit_std_offers::BODY_CHAT_RESPONSE_OPERATION,
        b"I am running the Tour.",
    )
    .unwrap();
    let second = host
        .execute(
            conduit_std_offers::BODY_CHAT_MESSAGE_OPERATION,
            b"Which host is present?",
        )
        .unwrap()
        .unwrap();
    let second = core::str::from_utf8(second).unwrap();
    assert!(second.contains("I am running the Tour."));
    assert!(second.contains("\"present_hosts\":1"));
    assert!(!second.contains("Latimer"));
}
