use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::PlannedGear;
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    BoundedValueRef, Failure, FailureCode, HostCallDisposition, HostCallId, PortId, RequestId,
    ValueRef,
};
use sha2::{Digest, Sha256};

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::BODY_CHAT_PROMPT_STD_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) static TURN_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::BODY_CHAT_TURN_PROMPT_STD_IMPLEMENTATION,
    budget,
    prepare,
};

// Fore order is message, response, context. Lowering numbers Host Calls
// in canonical contract order, shared by both prompt implementations.
const INPUT_HOST_CALLS: [HostCallId; 3] = [HostCallId(1), HostCallId(2), HostCallId(0)];

pub(super) struct BodyChatPromptBack {
    maximum_message_bytes: usize,
    context_ready: bool,
    committed_turn: bool,
    pending: Option<(RequestId, u16)>,
    next_request: u32,
    queued_human: Option<ValueRef>,
    forwarded_human: bool,
    closed: [bool; 3],
}

impl<const PORTS: usize> StepBack<PORTS> for BodyChatPromptBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if let Some((request, outcome)) = io.host_completion() {
            let Some((pending_request, port)) = self.pending else {
                return step_fail(FailureCode::InvalidLifecycle, 4);
            };
            if pending_request != request {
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
                        // Keep the pinned input until the kernel transfers it
                        // to the outgoing Cord in the committed step.
                        self.forwarded_human = true;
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
                    self.pending = None;
                    self.context_ready = true;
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
        // Fold an available completed response before the next human turn.
        let order = if self.committed_turn {
            [2_u16, 1, 0]
        } else {
            [2, 0, 1]
        };
        for port in order {
            if port != 2 && !self.context_ready {
                break;
            }
            let id = PortId(port);
            let Some(value) = io.input(id) else {
                continue;
            };
            if self.committed_turn && port == 1 && value.byte_len == 0 {
                // The initialized projection has no previous answer at startup.
                io.consume(id).expect("present empty history");
                return StepOutcome::Progress;
            }
            let maximum = match port {
                0 => self.maximum_message_bytes,
                2 => conduit_chat::MAXIMUM_BODY_CHAT_CONTEXT_BYTES,
                _ => conduit_chat::BodyChatMessage::MAXIMUM_BYTES,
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
            io.request_host_call(request, INPUT_HOST_CALLS[usize::from(port)], input)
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

    fn step_committed(&mut self) {
        if self.forwarded_human {
            self.queued_human = None;
            self.forwarded_human = false;
        }
    }

    fn retains_host_call_input(&self, _request: RequestId, value: ValueRef) -> bool {
        self.queued_human == Some(value)
    }

    fn cancel(&mut self) {
        self.pending = None;
        self.queued_human = None;
        self.forwarded_human = false;
        self.context_ready = false;
    }
}

const fn step_fail(code: FailureCode, detail: u16) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail })
}

impl BodyChatPromptBack {}

pub(super) struct BodyChatPromptHost {
    state: Option<conduit_chat::BodyChatPromptState>,
    context_digest: Option<[u8; 32]>,
    committed_turn: bool,
    instruction: Option<String>,
    output: Vec<u8>,
}

impl BodyChatPromptHost {
    fn new(committed_turn: bool) -> Self {
        Self {
            state: None,
            context_digest: None,
            committed_turn,
            instruction: None,
            output: Vec::with_capacity(conduit_chat::MAXIMUM_BODY_CHAT_PROMPT_BYTES),
        }
    }
    pub(super) fn from_placement(placement: &PlannedGear) -> Self {
        let mut host = Self::new(uses_committed_turn(placement));
        host.instruction = planned_instruction(placement).map(str::to_owned);
        host
    }

    pub(super) fn execute(
        &mut self,
        contract: &str,
        input: &[u8],
    ) -> Result<Option<&[u8]>, String> {
        match contract {
            conduit_std_offers::BODY_CHAT_CONTEXT_OPERATION => {
                let digest = Sha256::digest(input).into();
                if self.context_digest == Some(digest) {
                    return Ok(None);
                }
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
                self.context_digest = Some(digest);
                Ok(None)
            }
            conduit_std_offers::BODY_CHAT_MESSAGE_OPERATION => {
                let state = self
                    .state
                    .as_mut()
                    .ok_or("Body Chat message arrived before current body context")?;
                let request = if self.committed_turn {
                    let turn = conduit_tongues::decode_committed_user_message(input)
                        .map_err(|error| format!("Body Chat turn: {error:?}"))?;
                    if let Some(instruction) = self.instruction.as_deref() {
                        state.request_for_turn_with_instruction(
                            turn.text.as_bytes(),
                            &turn.turn_identity,
                            instruction,
                        )
                    } else {
                        state.request_for_turn(turn.text.as_bytes(), &turn.turn_identity)
                    }
                } else {
                    state.request(input)
                }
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
                if self.committed_turn {
                    return Ok(None);
                }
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
                | conduit_std_offers::BODY_CHAT_TURN_PROMPT_STD_IMPLEMENTATION
        )
    };
    if !fragment.placements.iter().any(selected) {
        return Vec::new();
    }
    fragment
        .placements
        .iter()
        .map(|placement| selected(placement).then(|| BodyChatPromptHost::from_placement(placement)))
        .collect()
}

fn uses_committed_turn(placement: &PlannedGear) -> bool {
    placement.implementation_id.as_str()
        == conduit_std_offers::BODY_CHAT_TURN_PROMPT_STD_IMPLEMENTATION
}

fn planned_instruction(placement: &PlannedGear) -> Option<&str> {
    let [entry] = placement.configuration.as_slice() else {
        return None;
    };
    match (entry.key.as_str(), &entry.value) {
        ("instruction", conduit_core::ConfigurationValue::Text(value)) => Some(value),
        _ => None,
    }
}

fn validate(placement: &PlannedGear) -> Result<usize, String> {
    let offer = if uses_committed_turn(placement) {
        conduit_std_offers::body_chat_turn_prompt_std_offer()
    } else {
        conduit_std_offers::body_chat_prompt_std_offer()
    };
    if placement.kind_id != offer.kind_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.execution_profile_id != offer.implementation.execution_profile_id
        || placement.artifact_id != offer.implementation.artifact_id
        || placement.inputs != offer.inputs
        || placement.outputs != offer.outputs
        || placement.host_calls != offer.host_calls
    {
        return Err("planned Body Chat prompt identity does not match installation".into());
    }
    if uses_committed_turn(placement) {
        if !placement.configuration.is_empty()
            && !planned_instruction(placement).is_some_and(|text| {
                !text.trim().is_empty()
                    && text.len() <= conduit_chat::MAXIMUM_BODY_CHAT_INSTRUCTION_BYTES
            })
        {
            return Err("planned Body Chat instruction exceeds its admitted text contract".into());
        }
    } else if !placement.configuration.is_empty() {
        return Err("legacy Body Chat prompt has no configured instruction".into());
    }
    Ok(offer.host_calls[usize::from(INPUT_HOST_CALLS[0].0)].maximum_input_bytes as usize)
}
fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    let maximum_message_bytes = validate(placement)?;
    Ok(BackBudget {
        value_items: 2,
        value_bytes: (conduit_chat::MAXIMUM_BODY_CHAT_PROMPT_BYTES + maximum_message_bytes) as u32,
        host_requests: 3,
        sign_items: 32,
        maximum_value_bytes: conduit_chat::MAXIMUM_BODY_CHAT_CONTEXT_BYTES as u32,
    })
}
fn prepare(
    placement: &PlannedGear,
    _values: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    let maximum_message_bytes = validate(placement)?;
    Ok(InstalledBack::BodyChatPrompt(BodyChatPromptBack {
        maximum_message_bytes,
        context_ready: false,
        committed_turn: uses_committed_turn(placement),
        pending: None,
        next_request: 0,
        queued_human: None,
        forwarded_human: false,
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

    #[test]
    fn both_prompt_offers_dispatch_each_fore_to_its_canonical_operation() {
        use conduit_std_offers::{
            body_chat_prompt_std_offer, body_chat_turn_prompt_std_offer,
            BODY_CHAT_CONTEXT_OPERATION, BODY_CHAT_MESSAGE_OPERATION, BODY_CHAT_RESPONSE_OPERATION,
        };
        for offer in [
            body_chat_prompt_std_offer(),
            body_chat_turn_prompt_std_offer(),
        ] {
            assert_eq!(offer.inputs.len(), INPUT_HOST_CALLS.len());
            assert_eq!(offer.host_calls.len(), INPUT_HOST_CALLS.len());
            assert!(offer
                .host_calls
                .windows(2)
                .all(|pair| pair[0].contract_id.as_str() < pair[1].contract_id.as_str()));
            let actual = INPUT_HOST_CALLS.into_iter().enumerate().map(|(i, call)| {
                (
                    offer.inputs[i].port_id.as_str(),
                    offer.host_calls[usize::from(call.0)].contract_id.as_str(),
                )
            });
            assert!(actual.eq([
                ("message", BODY_CHAT_MESSAGE_OPERATION),
                ("response", BODY_CHAT_RESPONSE_OPERATION),
                ("context", BODY_CHAT_CONTEXT_OPERATION),
            ]));
        }
    }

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

        let mut message =
            StepIo::test_frame([Some(human), None, None], [false; 3], [None; 3], None, 8);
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
        let mut host = BodyChatPromptHost::new(false);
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
