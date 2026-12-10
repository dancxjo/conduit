mod responder;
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

pub(super) static FINITE_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::FINITE_BODY_CHAT_PROMPT_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) struct BodyChatPromptBack {
    pending: Option<RequestId>,
    next_request: u32,
    queued_human: Option<ValueRef>,
    routed_outputs: [bool; 3],
    context_ready: bool,
    calls: [HostCallId; 3],
    closed: [bool; 3],
    finite_inputs: Option<[bool; 3]>,
}

impl<const PORTS: usize> StepBack<PORTS> for BodyChatPromptBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if let Some((request, outcome)) = io.host_completion() {
            if self.pending != Some(request) {
                return step_fail(FailureCode::InvalidLifecycle, 4);
            }
            match (outcome.disposition, outcome.output, outcome.failure) {
                (HostCallDisposition::Completed, Some(output), None) => {
                    let request_output = self.queued_human.is_some();
                    let primary = if request_output { 0 } else { 2 };
                    let ready = |port| {
                        !self.routed_outputs[usize::from(port)] || io.output_ready(PortId(port))
                    };
                    if !ready(primary) || (request_output && !ready(1)) {
                        return StepOutcome::Await;
                    }
                    io.consume_host_completion()
                        .expect("observed Body Chat output completion");
                    self.emit_routed(io, primary, output.value);
                    if self.routed_outputs[1] {
                        if let Some(human) = self.queued_human {
                            // Keep the completed input reference until the kernel routes it.
                            self.emit_routed(io, 1, human);
                        }
                    } else {
                        self.queued_human = None;
                    }
                    self.pending = None;
                    return StepOutcome::Progress;
                }
                (HostCallDisposition::Completed, None, None) => {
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
        self.queued_human = None;
        for port in [2, 1, 0] {
            if port != 2 && !self.context_ready {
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
            io.request_host_call(request, self.calls[usize::from(port)], input)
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
                return if self.finite_inputs.is_some_and(|connected| {
                    connected
                        .iter()
                        .zip(self.closed)
                        .all(|(&bound, closed)| !bound || closed)
                }) {
                    StepOutcome::Complete
                } else {
                    StepOutcome::Progress
                };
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
    }
}

const fn step_fail(code: FailureCode, detail: u16) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail })
}

impl BodyChatPromptBack {
    fn emit_routed<const PORTS: usize>(&self, io: &mut StepIo<PORTS>, port: u16, value: ValueRef) {
        if self.routed_outputs[usize::from(port)] {
            io.send(PortId(port), value)
                .expect("ready Body Chat output");
            // The kernel releases consumed Host Call values with no output.
        }
    }

    pub(super) fn bind_ports(
        &mut self,
        fragment: &conduit_core::PlanFragment,
        placement: &PlannedGear,
    ) {
        if self.finite_inputs.is_some() {
            self.finite_inputs = Some(["message", "response", "context"].map(|port| {
                fragment.connections.iter().any(|edge| {
                    edge.sink_placement_id == placement.placement_id
                        && edge.sink_port_id.as_str() == port
                        && edge.track == conduit_core::ConnectionTrack::Payload
                }) || fragment.fore_ports.iter().any(|fore| {
                    fore.placement_id == placement.placement_id
                        && fore.gear_port_id.as_str() == port
                        && fore.direction == conduit_core::PortDirection::Input
                        && fore.track == conduit_core::ConnectionTrack::Payload
                })
            }));
        }
        self.routed_outputs = ["request", "human-message", "body-message"].map(|port| {
            fragment.connections.iter().any(|edge| {
                edge.source_placement_id == placement.placement_id
                    && edge.source_port_id.as_str() == port
                    && edge.track == conduit_core::ConnectionTrack::Payload
            }) || fragment.fore_ports.iter().any(|fore| {
                fore.placement_id == placement.placement_id
                    && fore.gear_port_id.as_str() == port
                    && fore.direction == conduit_core::PortDirection::Output
                    && fore.track == conduit_core::ConnectionTrack::Payload
            })
        });
    }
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
    matches!(
        placement.implementation_id.as_str(),
        conduit_std_offers::BODY_CHAT_PROMPT_STD_IMPLEMENTATION
            | conduit_std_offers::FINITE_BODY_CHAT_PROMPT_IMPLEMENTATION
    )
}

pub(super) fn retained_backing_bytes(fragment: &conduit_core::PlanFragment) -> usize {
    let selected = fragment
        .placements
        .iter()
        .filter(|placement| selects_prompt(placement))
        .count();
    if selected == 0 {
        return 0;
    }
    fragment.placements.len() * core::mem::size_of::<Option<BodyChatPromptHost>>()
        + selected
            * (conduit_chat::PreparedBodyChatPrompt::history_backing_bytes()
                + conduit_chat::MAXIMUM_BODY_CHAT_PROMPT_BYTES
                + conduit_text::MAX_ADDRESS_NAME_BYTES)
}

pub(super) fn prepare_hosts(
    fragment: &conduit_core::PlanFragment,
) -> Result<Vec<Option<BodyChatPromptHost>>, String> {
    if !fragment.placements.iter().any(selects_prompt) {
        return Ok(Vec::new());
    }
    fragment
        .placements
        .iter()
        .map(responder::prepare_host)
        .collect()
}

fn is_finite(placement: &PlannedGear) -> bool {
    placement.implementation_id.as_str()
        == conduit_std_offers::FINITE_BODY_CHAT_PROMPT_IMPLEMENTATION
}

fn validate(placement: &PlannedGear) -> Result<(), String> {
    let offer = if is_finite(placement) {
        conduit_std_offers::finite_body_chat_prompt_offer()
    } else {
        conduit_std_offers::body_chat_prompt_std_offer()
    };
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
    let calls = [
        conduit_std_offers::BODY_CHAT_MESSAGE_OPERATION,
        conduit_std_offers::BODY_CHAT_RESPONSE_OPERATION,
        conduit_std_offers::BODY_CHAT_CONTEXT_OPERATION,
    ]
    .map(|contract| {
        placement
            .host_calls
            .iter()
            .position(|call| call.contract_id.as_str() == contract)
            .map(|index| HostCallId(index as u16))
            .ok_or("Body Chat port has no admitted Host Call")
    });
    let [message, response, context] = calls;
    Ok(InstalledBack::BodyChatPrompt(BodyChatPromptBack {
        pending: None,
        next_request: 0,
        queued_human: None,
        routed_outputs: [false; 3],
        context_ready: false,
        calls: [message?, response?, context?],
        closed: [false; 3],
        finite_inputs: is_finite(placement).then_some([false; 3]),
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

    #[test]
    fn installed_context_update_matches_owned_projection_without_allocating() {
        let mut context = conduit_chat::decode_body_conversation_context(&context()).unwrap();
        context.display_name = "Pete \"é\"\u{b}".into();
        let encoded = conduit_chat::encode_body_conversation_context(&context).unwrap();
        let mut host = BodyChatPromptHost::new();
        let probe = crate::allocation_probe::begin();
        host.execute(conduit_std_offers::BODY_CHAT_CONTEXT_OPERATION, &encoded)
            .unwrap();
        assert_eq!(probe.finish(), 0);
        let mut reference = conduit_chat::BodyChatPromptState::new(
            &encoded,
            conduit_chat::MAXIMUM_BODY_CHAT_HISTORY_ITEMS,
        )
        .unwrap();
        let input = b"Which Body is this?";
        let expected = reference.request(input).unwrap();
        let actual = host
            .execute(conduit_std_offers::BODY_CHAT_MESSAGE_OPERATION, input)
            .unwrap()
            .unwrap();
        assert_eq!(actual, expected.encoded_request);
        let mut malformed = encoded;
        malformed.push(b' ');
        assert!(host
            .execute(conduit_std_offers::BODY_CHAT_CONTEXT_OPERATION, &malformed)
            .is_err());
        let expected = reference.request(input).unwrap();
        assert_eq!(
            host.execute(conduit_std_offers::BODY_CHAT_MESSAGE_OPERATION, input)
                .unwrap()
                .unwrap(),
            expected.encoded_request
        );
    }

    #[test]
    fn installed_history_wraps_and_renders_without_allocating() {
        const COUNT: usize = conduit_chat::MAXIMUM_BODY_CHAT_HISTORY_ITEMS;
        let mut host = BodyChatPromptHost::new();
        let context = context();
        let mut reference = conduit_chat::BodyChatPromptState::new(&context, COUNT).unwrap();
        host.execute(conduit_std_offers::BODY_CHAT_CONTEXT_OPERATION, &context)
            .unwrap();
        for turn in 0..COUNT + 2 {
            let input = format!("Turn {turn}: \"what is current?\" {}", "é".repeat(120));
            let expected = reference.request(input.as_bytes()).unwrap();
            let probe = crate::allocation_probe::begin();
            let actual = host
                .execute(
                    conduit_std_offers::BODY_CHAT_MESSAGE_OPERATION,
                    input.as_bytes(),
                )
                .unwrap()
                .unwrap();
            assert_eq!(probe.finish(), 0);
            assert_eq!(actual, expected.encoded_request);
            reference.record_response(b"An answer.").unwrap();
            let probe = crate::allocation_probe::begin();
            let response = host
                .execute(
                    conduit_std_offers::BODY_CHAT_RESPONSE_OPERATION,
                    b"An answer.",
                )
                .unwrap()
                .unwrap();
            assert_eq!(probe.finish(), 0);
            assert_eq!(response, b"An answer.");
        }
    }
}

#[cfg(test)]
#[path = "body_chat_prompt_finite_tests.rs"]
mod finite_tests;
