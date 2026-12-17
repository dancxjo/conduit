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
    pending: Option<RequestId>,
    next_request: u32,
    queued_human: Option<ValueRef>,
    context_ready: bool,
    awaiting_reply: bool,
    closed: [bool; 3],
}

// The offer is canonically ordered by contract identity. The Fore order is
// message, response, context and therefore has a different ordinal.
const CONTEXT_CALL: HostCallId = HostCallId(0);
const MESSAGE_CALL: HostCallId = HostCallId(1);
const RESPONSE_CALL: HostCallId = HostCallId(2);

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
                        self.awaiting_reply = true;
                    } else {
                        if !io.output_ready(PortId(2)) {
                            return StepOutcome::Await;
                        }
                        io.consume_host_completion()
                            .expect("observed Body Chat response completion");
                        io.send(PortId(2), output.value)
                            .expect("ready Body Chat response output");
                        self.awaiting_reply = false;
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
        if self.pending.is_some() {
            return StepOutcome::Await;
        }
        // A fresh context must reach the provider before a queued human
        // message, including when both input Cords became ready together.
        for (port, call) in [(2, CONTEXT_CALL), (1, RESPONSE_CALL), (0, MESSAGE_CALL)] {
            if (port != 2 && !self.context_ready) || (port == 0 && self.awaiting_reply) {
                continue;
            }
            let id = PortId(port);
            let Some(value) = io.input(id) else {
                continue;
            };
            if port == 1 && !self.awaiting_reply {
                return step_fail(FailureCode::InvalidLifecycle, 8);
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
        self.context_ready = false;
        self.awaiting_reply = false;
    }
}

const fn step_fail(code: FailureCode, detail: u16) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail })
}

impl BodyChatPromptBack {}

pub(super) struct BodyChatPromptHost {
    state: conduit_chat::BodyChatPromptState,
    output: Vec<u8>,
}

impl BodyChatPromptHost {
    fn new() -> Self {
        Self {
            state: conduit_chat::BodyChatPromptState::prepare(
                conduit_chat::MAXIMUM_BODY_CHAT_HISTORY_ITEMS,
            )
            .expect("valid Body Chat history bound"),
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
                self.state
                    .replace_context(input)
                    .map_err(|error| format!("Body Chat context: {error:?}"))?;
                Ok(None)
            }
            conduit_std_offers::BODY_CHAT_MESSAGE_OPERATION => {
                let request = self
                    .state
                    .request(input)
                    .map_err(|error| format!("Body Chat message: {error:?}"))?;
                self.output.clear();
                self.output.extend_from_slice(&request.encoded_request);
                Ok(Some(&self.output))
            }
            conduit_std_offers::BODY_CHAT_RESPONSE_OPERATION => {
                self.state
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

fn is_prompt(placement: &PlannedGear) -> bool {
    placement.implementation_id.as_str() == conduit_std_offers::BODY_CHAT_PROMPT_STD_IMPLEMENTATION
}

pub(super) fn provider_preparation_bytes(fragment: &conduit_core::PlanFragment) -> usize {
    let prompts = fragment
        .placements
        .iter()
        .filter(|placement| is_prompt(placement))
        .count();
    if prompts == 0 {
        return 0;
    }
    fragment.placements.len() * core::mem::size_of::<Option<BodyChatPromptHost>>()
        + prompts
            * (conduit_chat::MAXIMUM_BODY_CHAT_PROMPT_BYTES
                + conduit_chat::MAXIMUM_BODY_CHAT_HISTORY_ITEMS
                    * core::mem::size_of::<conduit_chat::BodyChatHistoryItem>())
}

pub(super) fn prepare_hosts(
    fragment: &conduit_core::PlanFragment,
) -> Vec<Option<BodyChatPromptHost>> {
    if !fragment.placements.iter().any(is_prompt) {
        return Vec::new();
    }
    fragment
        .placements
        .iter()
        .map(|placement| is_prompt(placement).then(BodyChatPromptHost::new))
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
        context_ready: false,
        awaiting_reply: false,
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
    fn queued_chat_waits_for_context_installation() {
        let mut back = BodyChatPromptBack {
            pending: None,
            next_request: 0,
            queued_human: None,
            context_ready: false,
            awaiting_reply: false,
            closed: [false; 3],
        };
        let message = ValueRef {
            slot: 0,
            generation: 1,
            byte_len: 12,
        };
        let context = ValueRef {
            slot: 1,
            generation: 1,
            byte_len: 128,
        };
        let bytes = StepInputBytes::<3>::test_frame([None; 3], None);
        let queued = [Some(message), None, None];
        let mut initial = StepIo::<3>::test_frame(queued, [false; 3], [None; 3], None, 16);
        assert_eq!(back.step(&mut initial, &bytes), StepOutcome::Await);
        assert!(initial.test_host_request().is_none());

        let mut both = StepIo::<3>::test_frame(
            [Some(message), None, Some(context)],
            [false; 3],
            [None; 3],
            None,
            16,
        );
        assert_eq!(back.step(&mut both, &bytes), StepOutcome::Progress);
        assert_eq!(both.test_host_request().unwrap().1, CONTEXT_CALL);

        let mut pending = StepIo::<3>::test_frame(queued, [false; 3], [None; 3], None, 16);
        assert_eq!(back.step(&mut pending, &bytes), StepOutcome::Await);
        assert!(pending.test_host_request().is_none());

        let mut completed = StepIo::<3>::test_frame(
            queued,
            [false; 3],
            [None; 3],
            Some((
                RequestId(0),
                conduit_kernel::HostCallOutcome {
                    disposition: HostCallDisposition::Completed,
                    output: None,
                    failure: None,
                },
            )),
            16,
        );
        assert_eq!(back.step(&mut completed, &bytes), StepOutcome::Progress);
        let mut ready = StepIo::<3>::test_frame(queued, [false; 3], [None; 3], None, 16);
        assert_eq!(back.step(&mut ready, &bytes), StepOutcome::Progress);
        assert_eq!(ready.test_host_request().unwrap().1, MESSAGE_CALL);
    }

    #[test]
    fn follow_up_keeps_its_input_until_the_previous_reply_is_recorded() {
        let mut back = BodyChatPromptBack {
            pending: None,
            next_request: 0,
            queued_human: None,
            context_ready: true,
            awaiting_reply: true,
            closed: [false; 3],
        };
        let payload = |slot| ValueRef {
            slot,
            generation: 1,
            byte_len: 10,
        };
        let queued = [Some(payload(0)), None, None];
        let bytes = StepInputBytes::<3>::test_frame([None; 3], None);
        let mut held = StepIo::<3>::test_frame(queued, [false; 3], [None; 3], None, 16);
        assert_eq!(back.step(&mut held, &bytes), StepOutcome::Await);
        assert!(!held.test_consumed(PortId(0)));

        let mut both = StepIo::<3>::test_frame(
            [queued[0], Some(payload(1)), None],
            [false; 3],
            [None; 3],
            None,
            16,
        );
        assert_eq!(back.step(&mut both, &bytes), StepOutcome::Progress);
        assert_eq!(both.test_host_request().unwrap().1, RESPONSE_CALL);
        assert!(!both.test_consumed(PortId(0)));

        let mut completed = StepIo::<3>::test_frame(
            queued,
            [false; 3],
            [None, None, Some(10)],
            Some((
                RequestId(0),
                conduit_kernel::HostCallOutcome {
                    disposition: HostCallDisposition::Completed,
                    output: Some(BoundedValueRef::new(payload(2), 10).unwrap()),
                    failure: None,
                },
            )),
            16,
        );
        assert_eq!(back.step(&mut completed, &bytes), StepOutcome::Progress);
        assert_eq!(completed.test_output(PortId(2)), Some(payload(2)));
        assert!(!completed.test_consumed(PortId(0)));

        let mut ready = StepIo::<3>::test_frame(queued, [false; 3], [None; 3], None, 16);
        assert_eq!(back.step(&mut ready, &bytes), StepOutcome::Progress);
        assert_eq!(ready.test_host_request().unwrap().1, MESSAGE_CALL);
    }

    #[test]
    fn installed_prompt_host_owns_bounded_history_across_stateless_model_requests() {
        let mut host = BodyChatPromptHost::new();
        assert!(host
            .execute(
                conduit_std_offers::BODY_CHAT_MESSAGE_OPERATION,
                b"Too early"
            )
            .is_err());
        assert!(host
            .execute(
                conduit_std_offers::BODY_CHAT_RESPONSE_OPERATION,
                b"Too early"
            )
            .is_err());
        assert!(host.state.history().is_empty());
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
