use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::PlannedGear;
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    BoundedValueRef, Failure, FailureCode, HostCallDisposition, HostCallId, PortId, RequestId,
    ValueRef,
};

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::BODY_CHAT_PROMPT_STD_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) static SEEDED_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::SEEDED_BODY_CHAT_PROMPT_IMPLEMENTATION,
    budget,
    prepare,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Feedback {
    Seed,
    Ready,
    Response,
}

// The seeded Back orders the exact Host Calls canonically by contract ID.
const SEEDED_CALLS_BY_INPUT: [HostCallId; 3] = [HostCallId(1), HostCallId(2), HostCallId(0)];

pub(super) struct BodyChatPromptBack {
    pending: Option<RequestId>,
    next_request: u32,
    queued_human: Option<ValueRef>,
    emit_human: bool,
    feedback: Option<Feedback>,
    context_ready: bool,
    closed: [bool; 3],
}

impl<const PORTS: usize> StepBack<PORTS> for BodyChatPromptBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if let Some((request, outcome)) = io.host_completion() {
            if self.pending != Some(request) {
                return step_fail(FailureCode::InvalidLifecycle, 4);
            }
            match (outcome.disposition, outcome.output, outcome.failure) {
                (HostCallDisposition::Completed, Some(output), None) => {
                    if self.queued_human.is_some() {
                        if !io.output_ready(PortId(0)) || !io.output_ready(PortId(1)) {
                            return StepOutcome::Await;
                        }
                        let human = self.queued_human.expect("queued human message");
                        io.consume_host_completion()
                            .expect("observed Body Chat prompt completion");
                        io.send(PortId(0), output.value)
                            .expect("ready Body Chat prompt output");
                        io.send(PortId(1), human)
                            .expect("ready Body Chat human-message output");
                        self.queued_human = None;
                        if self.feedback.is_some() {
                            self.feedback = Some(Feedback::Response);
                        }
                    } else {
                        if !io.output_ready(PortId(2)) {
                            return StepOutcome::Await;
                        }
                        io.consume_host_completion()
                            .expect("observed Body Chat response completion");
                        io.send(PortId(2), output.value)
                            .expect("ready Body Chat response output");
                        if self.feedback.is_some() {
                            self.feedback = Some(Feedback::Ready);
                        }
                    }
                    self.pending = None;
                    return StepOutcome::Progress;
                }
                (HostCallDisposition::Completed, None, None) => {
                    io.consume_host_completion()
                        .expect("observed Body Chat state completion");
                    self.context_ready = true;
                    self.pending = None;
                    return StepOutcome::Progress;
                }
                (HostCallDisposition::Denied, _, _) => {
                    return step_fail(FailureCode::HostCallDenied, 2)
                }
                (_, _, Some(failure)) => return StepOutcome::Fail(failure),
                _ => return step_fail(FailureCode::HostCallFailed, 3),
            }
        }
        let order = if self.feedback.is_some() {
            [2, 1, 0]
        } else {
            [0, 1, 2]
        };
        for port in order {
            let id = PortId(port);
            let Some(value) = io.input(id) else {
                continue;
            };
            if let Some(feedback) = self.feedback {
                match (port, feedback, value.byte_len) {
                    (1, Feedback::Seed, 0) => {
                        io.consume(id).expect("present Body Chat feedback seed");
                        self.feedback = Some(Feedback::Ready);
                        return StepOutcome::Progress;
                    }
                    (1, Feedback::Response, bytes) if bytes > 0 => {}
                    (1, _, _) => return step_fail(FailureCode::InvalidInput, 8),
                    (0, Feedback::Ready, _) if self.context_ready => {}
                    (0, _, _) => continue,
                    _ => {}
                }
            }
            let maximum = if port == 2 {
                conduit_chat::MAXIMUM_BODY_CHAT_CONTEXT_BYTES
            } else {
                conduit_chat::BodyChatMessage::MAXIMUM_BYTES
            } as u32;
            let Ok(input) = BoundedValueRef::new(value, maximum) else {
                return step_fail(FailureCode::InvalidInput, 1);
            };
            let request = RequestId(self.next_request);
            let Some(next) = self.next_request.checked_add(1) else {
                return step_fail(FailureCode::IdentityCapacityExhausted, 6);
            };
            if port == 0 {
                self.queued_human =
                    Some(io.take_input(id).expect("present Body Chat human message"));
            } else {
                io.consume(id).expect("present Body Chat state input");
            }
            let call = if self.feedback.is_some() {
                SEEDED_CALLS_BY_INPUT[usize::from(port)]
            } else {
                HostCallId(port)
            };
            io.request_host_call(request, call, input)
                .expect("Body Chat prompt Host Call");
            self.next_request = next;
            self.pending = Some(request);
            return StepOutcome::Progress;
        }
        for port in 0..3_u16 {
            let id = PortId(port);
            if io.input_closed(id) && !self.closed[usize::from(port)] {
                io.consume_closed(id)
                    .expect("observed Body Chat input closure");
                self.closed[usize::from(port)] = true;
                return StepOutcome::Progress;
            }
        }
        StepOutcome::Await
    }

    fn retains_host_call_input(&self, _request: RequestId, value: ValueRef) -> bool {
        self.queued_human == Some(value)
    }

    fn cancel(&mut self) {
        self.pending = None;
        self.queued_human = None;
        self.emit_human = false;
    }
}

const fn step_fail(code: FailureCode, detail: u16) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail })
}

impl BodyChatPromptBack {}

pub(super) struct BodyChatPromptHost {
    state: Option<conduit_chat::BodyChatPromptState>,
    output: Vec<u8>,
}

impl BodyChatPromptHost {
    fn new() -> Self {
        Self {
            state: None,
            output: Vec::with_capacity(conduit_chat::MAXIMUM_BODY_CHAT_PROMPT_BYTES),
        }
    }
    pub(super) fn execute(
        &mut self,
        contract: &str,
        input: &[u8],
    ) -> Result<Option<&[u8]>, String> {
        match contract {
            conduit_std_offers::BODY_CHAT_CONTEXT_OPERATION => {
                if let Some(state) = &mut self.state {
                    state.replace_context(input)
                } else {
                    self.state = Some(
                        conduit_chat::BodyChatPromptState::new(
                            input,
                            conduit_chat::MAXIMUM_BODY_CHAT_HISTORY_ITEMS,
                        )
                        .map_err(|error| format!("Body Chat context: {error:?}"))?,
                    );
                    Ok(())
                }
                .map_err(|error| format!("Body Chat context: {error:?}"))?;
                Ok(None)
            }
            conduit_std_offers::BODY_CHAT_MESSAGE_OPERATION => {
                let request = self
                    .state
                    .as_mut()
                    .ok_or_else(|| {
                        "Body Chat message arrived before current body context".to_string()
                    })?
                    .request(input)
                    .map_err(|error| format!("Body Chat message: {error:?}"))?;
                self.output.clear();
                self.output.extend_from_slice(&request.encoded_request);
                Ok(Some(&self.output))
            }
            conduit_std_offers::BODY_CHAT_RESPONSE_OPERATION => {
                self.state
                    .as_mut()
                    .ok_or_else(|| {
                        "Body Chat response arrived before current body context".to_string()
                    })?
                    .record_response(input)
                    .map_err(|error| format!("Body Chat response: {error:?}"))?;
                self.output.clear();
                self.output.extend_from_slice(input);
                Ok(Some(&self.output))
            }
            _ => Err("unknown Body Chat prompt operation".into()),
        }
    }
}

pub(super) fn prepare_hosts(
    fragment: &conduit_core::PlanFragment,
) -> Vec<Option<BodyChatPromptHost>> {
    let selected = |placement: &conduit_core::PlannedGear| {
        matches!(
            placement.implementation_id.as_str(),
            conduit_std_offers::BODY_CHAT_PROMPT_STD_IMPLEMENTATION
                | conduit_std_offers::SEEDED_BODY_CHAT_PROMPT_IMPLEMENTATION
        )
    };
    if !fragment.placements.iter().any(selected) {
        return Vec::new();
    }
    fragment
        .placements
        .iter()
        .map(|placement| selected(placement).then(BodyChatPromptHost::new))
        .collect()
}

fn validate(placement: &PlannedGear) -> Result<(), String> {
    let offer = if placement.implementation_id.as_str()
        == conduit_std_offers::SEEDED_BODY_CHAT_PROMPT_IMPLEMENTATION
    {
        conduit_std_offers::seeded_body_chat_prompt_std_offer()
    } else {
        conduit_std_offers::body_chat_prompt_std_offer()
    };
    if placement.kind_id != offer.kind_id
        || placement.capability_id != offer.capability_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.execution_profile_id.as_str()
            != conduit_std_offers::BODY_CHAT_PROMPT_STD_PROFILE
        || placement.artifact_id != offer.implementation.artifact_id
        || placement.inputs != offer.inputs
        || placement.outputs != offer.outputs
        || placement.host_calls != offer.host_calls
    {
        return Err("planned body Chat prompt identity does not match installation".into());
    }
    Ok(())
}
fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    validate(placement)?;
    Ok(BackBudget {
        value_items: 2,
        value_bytes: (conduit_chat::MAXIMUM_BODY_CHAT_PROMPT_BYTES
            + conduit_chat::BodyChatMessage::MAXIMUM_BYTES) as u32,
        host_requests: 3,
        sign_items: 32,
        maximum_value_bytes: conduit_chat::MAXIMUM_BODY_CHAT_CONTEXT_BYTES as u32,
    })
}
fn prepare(
    placement: &PlannedGear,
    _values: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    validate(placement)?;
    Ok(InstalledBack::BodyChatPrompt(BodyChatPromptBack {
        pending: None,
        next_request: 0,
        queued_human: None,
        emit_human: false,
        feedback: (placement.implementation_id.as_str()
            == conduit_std_offers::SEEDED_BODY_CHAT_PROMPT_IMPLEMENTATION)
            .then_some(Feedback::Seed),
        context_ready: false,
        closed: [false; 3],
    }))
}

#[cfg(test)]
mod tests {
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
    fn seeded_prompt_discards_only_the_seed_and_serializes_replies() {
        use conduit_kernel::HostCallOutcome;

        let mut back = BodyChatPromptBack {
            pending: None,
            next_request: 0,
            queued_human: None,
            emit_human: false,
            feedback: Some(Feedback::Seed),
            context_ready: false,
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
        let mut second =
            StepIo::test_frame([Some(human), None, None], [false; 3], outputs, None, 8);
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
}
