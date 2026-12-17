use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::{ConfigurationValue, PlannedGear};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    BoundedValueRef, Failure, FailureCode, HostCallDisposition, HostCallId, PortId, RequestId,
};

mod reply_output;
use reply_output::ReplyOutput;

pub(super) const REPLY_EVENTS_BACKING_BYTES: usize = ReplyOutput::BACKING_BYTES;
const MAXIMUM_REPLY_HOST_REQUESTS: u32 = (conduit_ai::MAXIMUM_GENERATED_TEXT_CHUNKS
    + conduit_ai::MAXIMUM_GENERATED_REPLIES_PER_PLAY)
    as u32;
pub(super) static LOCAL_MODEL_REPLY_EVENTS_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_ai::LOCAL_MODEL_REPLY_EVENTS_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) static LOCAL_MODEL_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_ai::LOCAL_MODEL_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) struct LocalModelBack {
    maximum_input_bytes: u32,
    pending: Option<RequestId>,
    next_request: u32,
    closed: bool,
    flow: bool,
    emitted: bool,
    stream: bool,
    stream_complete: bool,
    reply_output: Option<ReplyOutput>,
    input: Option<conduit_kernel::ValueRef>,
}

impl<const PORTS: usize> StepBack<PORTS> for LocalModelBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, bytes: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if self.stream_complete || (self.emitted && !self.flow && !self.stream) || self.closed {
            return StepOutcome::Complete;
        }
        if let Some((request, outcome)) = io.host_completion() {
            if self.pending != Some(request) {
                return step_fail(FailureCode::InvalidLifecycle, 6);
            }
            match (outcome.disposition, outcome.output, outcome.failure) {
                (HostCallDisposition::Completed, Some(output), None) => {
                    if !io.output_ready(PortId(0)) {
                        return StepOutcome::Await;
                    }
                    if self.stream {
                        let Some(value) = self.input else {
                            return step_fail(FailureCode::InvalidLifecycle, 7);
                        };
                        let Ok(input) = BoundedValueRef::new(value, self.maximum_input_bytes)
                        else {
                            return step_fail(FailureCode::InvalidInput, 8);
                        };
                        if self.reply_output.is_some()
                            && self.next_request >= MAXIMUM_REPLY_HOST_REQUESTS
                        {
                            return step_fail(FailureCode::WorkBudgetExhausted, 9);
                        }
                        let next_request = RequestId(self.next_request);
                        let Some(next) = self.next_request.checked_add(1) else {
                            return step_fail(FailureCode::IdentityCapacityExhausted, 8);
                        };
                        if let Some(reply) = self.reply_output.as_mut() {
                            let Some(chunk) = bytes.host_output() else {
                                return step_fail(FailureCode::InvalidLifecycle, 9);
                            };
                            let Ok(length) = reply.stage(Some(chunk)) else {
                                return step_fail(FailureCode::InvalidInput, 9);
                            };
                            if !io.output_ready_for(PortId(0), length) {
                                reply.clear();
                                return StepOutcome::Await;
                            }
                            io.consume_host_completion()
                                .expect("observed streaming reply delta completion");
                            if io.send_prepared(PortId(0), length).is_err() {
                                return step_fail(FailureCode::WorkBudgetExhausted, 9);
                            }
                        } else {
                            io.consume_host_completion()
                                .expect("observed streaming local-model completion");
                            io.send(PortId(0), output.value)
                                .expect("ready local-model chunk output");
                        }
                        io.request_host_call(next_request, HostCallId(0), input)
                            .expect("next streaming local-model Host Call");
                        self.next_request = next;
                        self.pending = Some(next_request);
                    } else {
                        io.consume_host_completion()
                            .expect("observed local-model completion");
                        io.send(PortId(0), output.value)
                            .expect("ready local-model output");
                        self.pending = None;
                        self.emitted = true;
                    }
                    return StepOutcome::Progress;
                }
                (HostCallDisposition::Completed, None, None) if self.stream => {
                    if let Some(reply) = self.reply_output.as_mut() {
                        let Ok(length) = reply.stage(None) else {
                            return step_fail(FailureCode::StorageExhausted, 10);
                        };
                        if !io.output_ready_for(PortId(0), length) {
                            reply.clear();
                            return StepOutcome::Await;
                        }
                        if io.send_prepared(PortId(0), length).is_err() {
                            return step_fail(FailureCode::WorkBudgetExhausted, 10);
                        }
                        if reply.next_reply().is_none() {
                            return step_fail(FailureCode::IdentityCapacityExhausted, 10);
                        }
                        io.consume_host_completion()
                            .expect("observed streaming reply completion");
                        self.pending = None;
                        self.input = None;
                        return StepOutcome::Progress;
                    }
                    io.consume_host_completion()
                        .expect("observed local-model stream completion");
                    self.pending = None;
                    // The final Host Call still owns the retained request.
                    // Clearing Back retention lets completion release it once.
                    self.input = None;
                    self.stream_complete = true;
                    return StepOutcome::Complete;
                }
                (HostCallDisposition::Denied, _, _) => {
                    return step_fail(FailureCode::HostCallDenied, 2)
                }
                (HostCallDisposition::Cancelled, _, _) => {
                    return step_fail(FailureCode::Cancelled, 3)
                }
                (HostCallDisposition::Failed, _, _) => {
                    return StepOutcome::Fail(outcome.failure.unwrap_or(Failure {
                        code: FailureCode::HostCallFailed,
                        detail: 4,
                    }))
                }
                _ => return step_fail(FailureCode::InvalidLifecycle, 5),
            }
        }
        if self.reply_output.is_some() && self.pending.is_some() {
            return StepOutcome::Await;
        }
        if let Some(value) = io.input(PortId(0)) {
            if self.reply_output.as_ref().is_some_and(|reply| {
                !reply.can_start() || self.next_request >= MAXIMUM_REPLY_HOST_REQUESTS
            }) {
                return step_fail(FailureCode::WorkBudgetExhausted, 10);
            }
            if self.pending.is_some()
                || self.closed
                || (self.stream && self.input.is_some())
                || (!self.stream && !self.flow && self.emitted)
            {
                return step_fail(FailureCode::InvalidLifecycle, 6);
            }
            let Ok(input) = BoundedValueRef::new(value, self.maximum_input_bytes) else {
                return step_fail(FailureCode::InvalidInput, 1);
            };
            let request = RequestId(self.next_request);
            let Some(next) = self.next_request.checked_add(1) else {
                return step_fail(FailureCode::IdentityCapacityExhausted, 1);
            };
            if self.stream {
                self.input = Some(
                    io.take_input(PortId(0))
                        .expect("present streaming local-model input"),
                );
            } else {
                io.consume(PortId(0)).expect("present local-model input");
            }
            io.request_host_call(request, HostCallId(0), input)
                .expect("local-model Host Call");
            self.next_request = next;
            self.pending = Some(request);
            return StepOutcome::Progress;
        }
        if io.input_closed(PortId(0)) && self.pending.is_none() {
            io.consume_closed(PortId(0))
                .expect("observed local-model input closure");
            self.closed = true;
            return StepOutcome::Complete;
        }
        StepOutcome::Await
    }

    fn retains_host_call_input(
        &self,
        _request: RequestId,
        value: conduit_kernel::ValueRef,
    ) -> bool {
        self.input == Some(value)
    }

    fn prepared_output(&self, port: PortId) -> Option<&[u8]> {
        if port != PortId(0) {
            return None;
        }
        self.reply_output.as_ref().and_then(ReplyOutput::bytes)
    }

    fn step_committed(&mut self) {
        if let Some(reply) = self.reply_output.as_mut() {
            reply.clear();
        }
    }

    fn cancel(&mut self) {
        if let Some(reply) = self.reply_output.as_mut() {
            reply.clear();
        }
        self.pending = None;
        self.input = None;
    }
}

const fn step_fail(code: FailureCode, detail: u16) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail })
}

impl LocalModelBack {}

pub(super) fn validate(placement: &PlannedGear) -> Result<(), String> {
    let kind = placement.kind_id.as_str();
    let contract = conduit_ai::llm_contract(kind)
        .ok_or_else(|| "planned local-model Kind is not an L0 semantic contract".to_string())?;
    let fore_matches = placement.kind_contract_revision == contract.kind_contract_revision
        && placement.inputs == contract.inputs
        && placement.outputs == contract.outputs;
    if !matches!(
        kind,
        conduit_ai::LLM_GENERATE_KIND
            | conduit_ai::LLM_GENERATE_FLOW_KIND
            | conduit_ai::LLM_CLASSIFY_KIND
            | conduit_ai::LLM_EXTRACT_KIND
            | conduit_ai::LLM_EMBED_KIND
            | conduit_ai::LLM_INTERPRET_KIND
            | conduit_ai::LLM_PRESENT_KIND
            | conduit_ai::LLM_STREAM_GENERATE_KIND
            | conduit_ai::LLM_GENERATE_REPLY_EVENTS_KIND
    ) {
        return Err("planned local-model Kind has no installed Back".into());
    }
    let implementation = match kind {
        conduit_ai::LLM_GENERATE_REPLY_EVENTS_KIND => {
            conduit_ai::LOCAL_MODEL_REPLY_EVENTS_IMPLEMENTATION
        }
        _ => conduit_ai::LOCAL_MODEL_IMPLEMENTATION,
    };
    if !fore_matches
        || placement.execution_profile_id.as_str() != conduit_ai::LOCAL_MODEL_EXECUTION_PROFILE
        || placement.implementation_id.as_str() != implementation
        || !placement
            .artifact_id
            .as_str()
            .starts_with(conduit_ai::LOCAL_MODEL_ARTIFACT)
        || placement.host_calls.len() != 1
        || placement.host_calls[0].contract_id.as_str() != conduit_ai::LOCAL_MODEL_OPERATION
    {
        return Err("planned local-model identity does not match its installation".to_string());
    }
    for key in [
        "maximum-input-bytes",
        "maximum-context-items",
        "maximum-output-bytes",
        "maximum-work-units",
        "maximum-history-items",
    ] {
        configuration_count(placement, key)?;
    }
    Ok(())
}

pub(super) fn configuration_count(placement: &PlannedGear, key: &str) -> Result<u64, String> {
    placement
        .configuration
        .iter()
        .find_map(|entry| match (&*entry.key, &entry.value) {
            (candidate, ConfigurationValue::U64(value)) if candidate == key => Some(*value),
            _ => None,
        })
        .ok_or_else(|| format!("local-model configuration '{key}' is missing"))
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    validate(placement)?;
    let maximum_input_bytes = u32::try_from(configuration_count(placement, "maximum-input-bytes")?)
        .map_err(|_| "local-model input bound does not fit the kernel".to_string())?;
    let maximum_output_bytes =
        u32::try_from(configuration_count(placement, "maximum-output-bytes")?)
            .map_err(|_| "local-model output bound does not fit the kernel".to_string())?;
    let kind = placement.kind_id.as_str();
    let replies = kind == conduit_ai::LLM_GENERATE_REPLY_EVENTS_KIND;
    let streaming = replies || kind == conduit_ai::LLM_STREAM_GENERATE_KIND;
    let chunk = conduit_ai::MAXIMUM_GENERATED_TEXT_CHUNK_VALUE_BYTES as u32;
    let envelope = conduit_ai::MAXIMUM_GENERATED_REPLY_EVENT_BYTES as u32;
    let (value_items, value_bytes, maximum_value_bytes) = if replies {
        let bytes = maximum_input_bytes
            .checked_add(chunk)
            .and_then(|bytes| bytes.checked_add(envelope))
            .ok_or("local-model reply value budget overflow")?;
        (3, bytes, maximum_input_bytes.max(chunk).max(envelope))
    } else if streaming {
        (
            conduit_ai::MAXIMUM_GENERATED_TEXT_CHUNKS as u16,
            maximum_output_bytes.saturating_add(
                (conduit_ai::MAXIMUM_GENERATED_TEXT_CHUNKS as u32).saturating_mul(128),
            ),
            maximum_input_bytes.max(chunk),
        )
    } else {
        (
            1,
            maximum_output_bytes,
            maximum_input_bytes.max(maximum_output_bytes),
        )
    };
    Ok(BackBudget {
        value_items,
        value_bytes,
        host_requests: if replies {
            MAXIMUM_REPLY_HOST_REQUESTS as usize
        } else if streaming {
            conduit_ai::MAXIMUM_GENERATED_TEXT_CHUNKS as usize + 1
        } else {
            1
        },
        sign_items: 32,
        maximum_value_bytes,
    })
}

fn prepare(
    placement: &PlannedGear,
    _values: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    validate(placement)?;
    let replies = placement.kind_id.as_str() == conduit_ai::LLM_GENERATE_REPLY_EVENTS_KIND;
    Ok(InstalledBack::LocalModel(LocalModelBack {
        maximum_input_bytes: u32::try_from(configuration_count(placement, "maximum-input-bytes")?)
            .map_err(|_| "local-model input bound does not fit the kernel".to_string())?,
        pending: None,
        next_request: 0,
        closed: false,
        flow: placement.kind_id.as_str() == conduit_ai::LLM_GENERATE_FLOW_KIND,
        emitted: false,
        stream: replies || placement.kind_id.as_str() == conduit_ai::LLM_STREAM_GENERATE_KIND,
        reply_output: replies.then(ReplyOutput::prepare),
        stream_complete: false,
        input: None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_kernel::{
        scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
        HostCallOutcome, ValueRef,
    };

    fn value(slot: u16, bytes: u32) -> ValueRef {
        ValueRef {
            slot,
            generation: 1,
            byte_len: bytes,
        }
    }

    #[test]
    fn streaming_operation_retains_request_until_final_completion() {
        let mut operation = LocalModelBack {
            maximum_input_bytes: 64,
            pending: None,
            next_request: 0,
            closed: false,
            flow: false,
            emitted: false,
            stream: true,
            stream_complete: false,
            reply_output: None,
            input: None,
        };
        let input = value(1, 12);
        let mut io = StepIo::test_frame([Some(input)], [false], [Some(64)], None, 8);
        assert_eq!(
            operation.step(&mut io, &StepInputBytes::test_frame([None], None)),
            StepOutcome::Progress
        );
        assert!(io.test_consumed(PortId(0)));
        assert!(io.test_retained(PortId(0)));
        assert_eq!(
            io.test_host_request().map(|request| request.0),
            Some(RequestId(0))
        );
        let mut io = StepIo::test_frame(
            [None],
            [false],
            [Some(64)],
            Some((
                RequestId(0),
                HostCallOutcome {
                    disposition: HostCallDisposition::Completed,
                    output: Some(BoundedValueRef::new(value(2, 20), 64).unwrap()),
                    failure: None,
                },
            )),
            8,
        );
        assert_eq!(
            operation.step(&mut io, &StepInputBytes::test_frame([None], None)),
            StepOutcome::Progress
        );
        assert_eq!(io.test_output(PortId(0)), Some(value(2, 20)));
        assert_eq!(
            io.test_host_request().map(|request| request.0),
            Some(RequestId(1))
        );
        let mut io = StepIo::test_frame(
            [None],
            [false],
            [Some(64)],
            Some((
                RequestId(1),
                HostCallOutcome {
                    disposition: HostCallDisposition::Completed,
                    output: None,
                    failure: None,
                },
            )),
            8,
        );
        assert_eq!(
            operation.step(&mut io, &StepInputBytes::test_frame([None], None)),
            StepOutcome::Complete
        );
        assert!(io.test_host_completion_consumed());
        // Completion owns this request; an explicit discard would release it twice.
        assert!(!io.test_discards().contains(&Some(input)));
        assert!(!StepBack::<1>::retains_host_call_input(
            &operation,
            RequestId(1),
            input
        ));
    }
}

#[cfg(test)]
#[path = "local_model_back/reply_flow_tests.rs"]
mod reply_flow_tests;
