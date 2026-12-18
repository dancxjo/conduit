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

pub(super) struct BodyChatPromptBack {
    pending: Option<(RequestId, u16)>,
    next_request: u32,
    context_ready: bool,
    queued_human: Option<ValueRef>,
    emit_human: bool,
    closed: [bool; 3],
}

impl<const PORTS: usize> StepBack<PORTS> for BodyChatPromptBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if let Some((request, outcome)) = io.host_completion() {
            let Some((expected, port)) = self.pending else {
                return step_fail(FailureCode::InvalidLifecycle, 4);
            };
            if request != expected {
                return step_fail(FailureCode::InvalidLifecycle, 4);
            }
            match (outcome.disposition, outcome.output, outcome.failure) {
                (HostCallDisposition::Completed, Some(output), None) if port != 2 => {
                    if let Some(human) = self.queued_human {
                        if !io.output_ready_for(PortId(0), output.value.byte_len)
                            || !io.output_ready_for(PortId(1), human.byte_len)
                        {
                            return StepOutcome::Await;
                        }
                        io.consume_host_completion()
                            .expect("observed Body Chat prompt completion");
                        io.send(PortId(0), output.value)
                            .expect("ready Body Chat prompt output");
                        io.send(PortId(1), human)
                            .expect("ready Body Chat human-message output");
                        self.emit_human = true;
                    } else {
                        if !io.output_ready_for(PortId(2), output.value.byte_len) {
                            return StepOutcome::Await;
                        }
                        io.consume_host_completion()
                            .expect("observed Body Chat response completion");
                        io.send(PortId(2), output.value)
                            .expect("ready Body Chat response output");
                    }
                    self.pending = None;
                    return StepOutcome::Progress;
                }
                (HostCallDisposition::Completed, None, None) if port == 2 => {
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
        if self.pending.is_some() {
            return StepOutcome::Await;
        }
        if !self.context_ready
            && self.closed[2]
            && [PortId(0), PortId(1)]
                .iter()
                .any(|port| io.input(*port).is_some())
        {
            return step_fail(FailureCode::InvalidLifecycle, 7);
        }
        let input_order: &[u16] = if self.context_ready { &[0, 1, 2] } else { &[2] };
        for &port in input_order {
            let id = PortId(port);
            let Some(value) = io.input(id) else {
                continue;
            };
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
            io.request_host_call(request, HostCallId(port), input)
                .expect("Body Chat prompt Host Call");
            self.next_request = next;
            self.pending = Some((request, port));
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

    fn step_committed(&mut self) {
        if self.emit_human {
            self.queued_human = None;
            self.emit_human = false;
        }
    }

    fn cancel(&mut self) {
        self.pending = None;
        self.context_ready = false;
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
        placement.implementation_id.as_str()
            == conduit_std_offers::BODY_CHAT_PROMPT_STD_IMPLEMENTATION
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
    let offer = conduit_std_offers::body_chat_prompt_std_offer();
    if placement.kind_id != offer.kind_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.execution_profile_id.as_str()
            != conduit_std_offers::BODY_CHAT_PROMPT_STD_PROFILE
        || placement.artifact_id.as_str() != conduit_std_offers::BODY_CHAT_PROMPT_STD_ARTIFACT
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
        context_ready: false,
        queued_human: None,
        emit_human: false,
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

    fn pending_back(human: Option<ValueRef>) -> BodyChatPromptBack {
        BodyChatPromptBack {
            pending: Some((RequestId(3), if human.is_some() { 0 } else { 1 })),
            next_request: 4,
            context_ready: true,
            queued_human: human,
            emit_human: false,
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

        let mut early =
            StepIo::test_frame([Some(human), None, None], [false; 3], [None; 3], None, 8);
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
        assert_eq!(both.test_host_request().unwrap().1, HostCallId(2));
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

        let mut message =
            StepIo::test_frame([Some(human), None, None], [false; 3], [None; 3], None, 8);
        assert_eq!(back.step(&mut message, &input), StepOutcome::Progress);
        assert_eq!(message.test_host_request().unwrap().1, HostCallId(0));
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
        let mut waiting =
            StepIo::test_frame([Some(reply), None, None], [false; 3], [None; 3], None, 8);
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
