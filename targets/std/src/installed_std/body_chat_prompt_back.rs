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
    context_ready: bool,
    awaiting_response: bool,
    feedback: Option<Feedback>,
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
                        self.emit_human = true;
                        self.awaiting_response = io.input_connected(PortId(1));
                        if self.feedback.is_some() {
                            self.feedback = Some(Feedback::Response);
                        }
                    } else {
                        let output_port = PortId(2);
                        let publish = io.output_connected(output_port);
                        if publish && !io.output_ready_for(output_port, output.value.byte_len) {
                            return StepOutcome::Await;
                        }
                        io.consume_host_completion()
                            .expect("observed Body Chat response completion");
                        self.awaiting_response = false;
                        if self.feedback.is_some() {
                            self.feedback = Some(Feedback::Ready);
                        }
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

    fn step_committed(&mut self) {
        if self.emit_human {
            self.queued_human = None;
            self.emit_human = false;
        }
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
    matches!(
        placement.implementation_id.as_str(),
        conduit_std_offers::BODY_CHAT_PROMPT_STD_IMPLEMENTATION
            | conduit_std_offers::SEEDED_BODY_CHAT_PROMPT_IMPLEMENTATION
    )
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
        awaiting_response: false,
        closed: [false; 3],
    }))
}

#[cfg(test)]
mod tests;
