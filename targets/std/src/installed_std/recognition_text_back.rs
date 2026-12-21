//! Installed projection from a canonical recognition result to bounded text.

use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::PlannedGear;
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    BoundedValueRef, Failure, FailureCode, HostCallDisposition, HostCallId, PortId, RequestId,
};

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::RECOGNITION_TO_TEXT_STD_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) struct RecognitionTextBack {
    pending: Option<RequestId>,
    next_request: u32,
    emitted: bool,
    flow: bool,
}

impl<const PORTS: usize> StepBack<PORTS> for RecognitionTextBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if self.emitted && !self.flow {
            return StepOutcome::Complete;
        }
        if let Some((request, outcome)) = io.host_completion() {
            if self.pending != Some(request) {
                return step_fail(FailureCode::InvalidLifecycle, 4);
            }
            match (outcome.disposition, outcome.output, outcome.failure) {
                (HostCallDisposition::Completed, Some(output), None) => {
                    if !io.output_ready_for(PortId(0), output.value.byte_len) {
                        return StepOutcome::Await;
                    }
                    io.consume_host_completion()
                        .expect("observed recognition-to-text completion");
                    io.send(PortId(0), output.value)
                        .expect("ready recognized text output");
                    self.pending = None;
                    self.emitted = true;
                    StepOutcome::Progress
                }
                (HostCallDisposition::Denied, _, _) => step_fail(FailureCode::HostCallDenied, 2),
                (_, _, Some(failure)) => StepOutcome::Fail(failure),
                _ => step_fail(FailureCode::HostCallFailed, 3),
            }
        } else if let Some(value) = io.input(PortId(0)) {
            if self.pending.is_some() {
                // A following committed turn stays on its Cord until this result is delivered.
                return if self.flow {
                    StepOutcome::Await
                } else {
                    step_fail(FailureCode::InvalidLifecycle, 4)
                };
            }
            let maximum = if self.flow {
                conduit_tongues::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES as u32
            } else {
                conduit_tongues::MAXIMUM_RECOGNITION_RESULT_BYTES as u32
            };
            let Ok(input) = BoundedValueRef::new(value, maximum) else {
                return step_fail(FailureCode::InvalidInput, 1);
            };
            let request = RequestId(self.next_request);
            let Some(next) = self.next_request.checked_add(1) else {
                return step_fail(FailureCode::IdentityCapacityExhausted, 1);
            };
            io.consume(PortId(0))
                .expect("present recognition result input");
            io.request_host_call(request, HostCallId(0), input)
                .expect("recognition-to-text Host Call");
            self.next_request = next;
            self.pending = Some(request);
            StepOutcome::Progress
        } else if self.flow && io.input_closed(PortId(0)) && self.pending.is_none() {
            io.consume_closed(PortId(0))
                .expect("observed recognition stream closure");
            StepOutcome::Complete
        } else {
            StepOutcome::Await
        }
    }

    fn cancel(&mut self) {
        self.pending = None;
    }
}

const fn step_fail(code: FailureCode, detail: u16) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail })
}

impl RecognitionTextBack {}

fn validate(placement: &PlannedGear) -> Result<(), String> {
    let offer = if placement.kind_id.as_str() == conduit_tongues::COMMITTED_TURN_TO_TEXT_KIND {
        conduit_std_offers::committed_turn_to_text_std_offer()
    } else {
        conduit_std_offers::recognition_to_text_std_offer()
    };
    if placement.kind_id != offer.kind_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.execution_profile_id.as_str()
            != conduit_std_offers::RECOGNITION_TO_TEXT_STD_PROFILE
        || placement.implementation_id.as_str()
            != conduit_std_offers::RECOGNITION_TO_TEXT_STD_IMPLEMENTATION
        || placement.artifact_id.as_str() != conduit_std_offers::RECOGNITION_TO_TEXT_STD_ARTIFACT
        || placement.inputs != offer.inputs
        || placement.outputs != offer.outputs
        || placement.host_calls != offer.host_calls
        || !placement.configuration.is_empty()
    {
        return Err("planned recognition-to-text identity does not match installation".into());
    }
    Ok(())
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    validate(placement)?;
    Ok(BackBudget {
        value_items: 1,
        value_bytes: conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES as u32,
        host_requests: 1,
        sign_items: 16,
        maximum_value_bytes: if placement.kind_id.as_str()
            == conduit_tongues::COMMITTED_TURN_TO_TEXT_KIND
        {
            conduit_tongues::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES as u32
        } else {
            conduit_tongues::RECOGNITION_RESULT_QUEUE_BYTES
        },
    })
}

fn prepare(
    placement: &PlannedGear,
    _values: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    validate(placement)?;
    Ok(InstalledBack::RecognitionText(RecognitionTextBack {
        pending: None,
        next_request: 0,
        emitted: false,
        flow: placement.kind_id.as_str() == conduit_tongues::COMMITTED_TURN_TO_TEXT_KIND,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_kernel::{HostCallOutcome, ValueRef};

    #[test]
    fn recognized_text_retains_completion_until_full_cord_byte_credit() {
        for flow in [false, true] {
            let id = RequestId(8);
            let mut back = RecognitionTextBack {
                pending: Some(id),
                next_request: 9,
                emitted: false,
                flow,
            };
            let value = ValueRef {
                slot: 0,
                generation: 1,
                byte_len: 12,
            };
            let completion = Some((
                id,
                HostCallOutcome {
                    disposition: HostCallDisposition::Completed,
                    output: Some(BoundedValueRef::new(value, 12).unwrap()),
                    failure: None,
                },
            ));
            let bytes = StepInputBytes::test_frame([None], None);
            let queued = flow.then_some(ValueRef { slot: 1, ..value });
            if flow {
                let mut waiting = StepIo::test_frame([queued], [false], [Some(12)], None, 8);
                assert_eq!(back.step(&mut waiting, &bytes), StepOutcome::Await);
                assert!(!waiting.test_consumed(PortId(0)));
                assert_eq!(back.pending, Some(id));
                assert_eq!(back.next_request, 9);
            }
            let mut blocked = StepIo::test_frame([queued], [false], [Some(11)], completion, 8);
            assert_eq!(back.step(&mut blocked, &bytes), StepOutcome::Await);
            assert_eq!(back.pending, Some(id));
            assert!(!blocked.test_consumed(PortId(0)));
            assert!(!blocked.test_host_completion_consumed());
            assert_eq!(blocked.test_output(PortId(0)), None);

            let mut ready = StepIo::test_frame([queued], [false], [Some(12)], completion, 8);
            assert_eq!(back.step(&mut ready, &bytes), StepOutcome::Progress);
            assert!(ready.test_host_completion_consumed());
            assert_eq!(ready.test_output(PortId(0)), Some(value));
            assert!(!ready.test_consumed(PortId(0)));
            assert_eq!(back.pending, None);
            let mut next = StepIo::test_frame([queued], [false], [Some(12)], None, 8);
            if flow {
                assert_eq!(back.step(&mut next, &bytes), StepOutcome::Progress);
                assert!(next.test_consumed(PortId(0)));
                assert_eq!(back.pending, Some(RequestId(9)));
                assert_eq!(back.next_request, 10);
            } else {
                assert_eq!(back.step(&mut next, &bytes), StepOutcome::Complete);
            }
        }
    }
}
