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

// Lowering numbers Host Calls in contract order, independently of Fore ports.
const INPUT_HOST_CALLS: [HostCallId; 3] = [HostCallId(1), HostCallId(2), HostCallId(0)];

pub(super) struct BodyChatPromptBack {
    pending: Option<RequestId>,
    next_request: u32,
    queued_human: Option<ValueRef>,
    emit_human: bool,
    context_ready: bool,
    awaiting_response: bool,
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
                        self.queued_human = None;
                        self.awaiting_response = io.input_connected(PortId(1));
                    } else {
                        let output_port = PortId(2);
                        let publish = io.output_connected(output_port);
                        if publish && !io.output_ready_for(output_port, output.value.byte_len) {
                            return StepOutcome::Await;
                        }
                        io.consume_host_completion()
                            .expect("observed Body Chat response completion");
                        self.awaiting_response = false;
                        if publish {
                            io.send(output_port, output.value)
                                .expect("ready Body Chat response output");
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
        for port in [2_u16, 1, 0] {
            if port == 0 && (!self.context_ready || self.awaiting_response) {
                continue;
            }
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
            io.request_host_call(request, INPUT_HOST_CALLS[usize::from(port)], input)
                .expect("Body Chat prompt Host Call");
            self.next_request = next;
            self.pending = Some(request);
            return StepOutcome::Progress;
        }
        for port in 0..3_u16 {
            let id = PortId(port);
            if io.input_closed(id) && !self.closed[usize::from(port)] {
                if (port == 2 && !self.context_ready) || (port == 1 && self.awaiting_response) {
                    return step_fail(FailureCode::InvalidLifecycle, 7);
                }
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

pub(super) struct BodyChatPromptHost {
    state: conduit_chat::PreparedBodyChatPrompt,
    output: Box<[u8; conduit_chat::MAXIMUM_BODY_CHAT_PROMPT_BYTES]>,
}

impl BodyChatPromptHost {
    fn new() -> Self {
        Self {
            state: conduit_chat::PreparedBodyChatPrompt::prepare(
                conduit_chat::MAXIMUM_BODY_CHAT_HISTORY_ITEMS,
            )
            .expect("installed Body Chat history capacity"),
            output: Box::new([0; conduit_chat::MAXIMUM_BODY_CHAT_PROMPT_BYTES]),
        }
    }

    pub(super) fn execute(
        &mut self,
        contract: &str,
        input: &[u8],
    ) -> Result<Option<&[u8]>, String> {
        match contract {
            conduit_std_offers::BODY_CHAT_CONTEXT_OPERATION => {
                self.state
                    .replace_context(input)
                    .map_err(|error| format!("Body Chat context: {error:?}"))?;
                Ok(None)
            }
            conduit_std_offers::BODY_CHAT_MESSAGE_OPERATION => {
                let length = self
                    .state
                    .request_into(input, &mut self.output)
                    .map_err(|error| format!("Body Chat message: {error:?}"))?;
                Ok(Some(&self.output[..length]))
            }
            conduit_std_offers::BODY_CHAT_RESPONSE_OPERATION => {
                self.state
                    .record_response(input)
                    .map_err(|error| format!("Body Chat response: {error:?}"))?;
                self.output[..input.len()].copy_from_slice(input);
                Ok(Some(&self.output[..input.len()]))
            }
            _ => Err("unknown Body Chat prompt operation".into()),
        }
    }
}

fn selects_prompt(placement: &PlannedGear) -> bool {
    placement.implementation_id.as_str() == conduit_std_offers::BODY_CHAT_PROMPT_STD_IMPLEMENTATION
}

pub(super) fn retained_backing_bytes(
    fragment: &conduit_core::PlanFragment,
) -> Result<usize, String> {
    let prompts = fragment
        .placements
        .iter()
        .filter(|placement| selects_prompt(placement))
        .count();
    if prompts == 0 {
        return Ok(0);
    }
    let provider = conduit_chat::PreparedBodyChatPrompt::history_backing_bytes()
        + conduit_chat::MAXIMUM_BODY_CHAT_PROMPT_BYTES;
    prompts
        .checked_mul(provider)
        .and_then(|bytes| {
            fragment
                .placements
                .len()
                .checked_mul(core::mem::size_of::<Option<BodyChatPromptHost>>())
                .and_then(|table| bytes.checked_add(table))
        })
        .ok_or_else(|| "Body Chat prompt backing exceeds the installed extent".into())
}

pub(super) fn prepare_hosts(
    fragment: &conduit_core::PlanFragment,
) -> Vec<Option<BodyChatPromptHost>> {
    if !fragment.placements.iter().any(selects_prompt) {
        return Vec::new();
    }
    fragment
        .placements
        .iter()
        .map(|placement| selects_prompt(placement).then(BodyChatPromptHost::new))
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
        queued_human: None,
        emit_human: false,
        context_ready: false,
        awaiting_response: false,
        closed: [false; 3],
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_inputs_dispatch_their_declared_operations() {
        let offer = conduit_std_offers::body_chat_prompt_std_offer();
        let operations =
            INPUT_HOST_CALLS.map(|call| offer.host_calls[usize::from(call.0)].contract_id.as_str());
        assert_eq!(
            operations,
            [
                conduit_std_offers::BODY_CHAT_MESSAGE_OPERATION,
                conduit_std_offers::BODY_CHAT_RESPONSE_OPERATION,
                conduit_std_offers::BODY_CHAT_CONTEXT_OPERATION,
            ]
        );
    }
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
            awaiting_response: false,
            closed: [false; 3],
        };
        let bytes = StepInputBytes::test_frame([Some(b"x"), None, Some(b"c")], None);
        let mut early =
            StepIo::test_frame([Some(text), None, None], [false; 3], [None; 3], None, 8);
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
            Some(INPUT_HOST_CALLS[2])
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
            Some(INPUT_HOST_CALLS[1])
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
