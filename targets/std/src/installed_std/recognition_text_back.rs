//! Installed projection from a canonical recognition result to bounded text.

use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::PlannedGear;
use conduit_kernel::{
    BoundedValueRef, Failure, FailureCode, HostCallDisposition, HostCallId, PortId, RequestId,
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
};

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::RECOGNITION_TO_TEXT_STD_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) static ADDRESSED_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::ADDRESSED_TURN_TO_TEXT_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) static ADDRESSED_CLIP_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::ADDRESSED_CLIP_TO_TEXT_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) struct RecognitionTextBack {
    pending: Option<RequestId>,
    next_request: u32,
    emitted: bool,
    flow: bool,
    address: Option<Box<AddressedProjection>>,
}

impl<const PORTS: usize> StepBack<PORTS> for RecognitionTextBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, bytes: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if let Some(address) = self.address.as_mut() {
            return address.step(io, bytes);
        }
        if self.emitted && !self.flow {
            return StepOutcome::Complete;
        }
        if let Some((request, outcome)) = io.host_completion() {
            if self.pending != Some(request) {
                return step_fail(FailureCode::InvalidLifecycle, 4);
            }
            match (outcome.disposition, outcome.output, outcome.failure) {
                (HostCallDisposition::Completed, Some(output), None) => {
                    if !io.output_ready(PortId(0)) {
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
            if self.pending.is_some() || (!self.flow && self.emitted) {
                return step_fail(FailureCode::InvalidLifecycle, 4);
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
        if let Some(address) = self.address.as_mut() {
            address.length = 0;
        }
    }

    fn prepared_output(&self, port: PortId) -> Option<&[u8]> {
        self.address
            .as_ref()
            .filter(|value| port == PortId(0) && value.length != 0)
            .map(|value| &value.output[..value.length])
    }

    fn step_committed(&mut self) {
        if let Some(address) = self.address.as_mut() {
            address.length = 0;
        }
    }
}

struct AddressedProjection {
    name: Box<str>,
    committed_clip: bool,
    output: [u8; conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES],
    length: usize,
}

impl AddressedProjection {
    fn step<const PORTS: usize>(
        &mut self,
        io: &mut StepIo<PORTS>,
        bytes: &StepInputBytes<'_, PORTS>,
    ) -> StepOutcome {
        let port = PortId(0);
        let Some(input) = bytes.input(port) else {
            if !io.input_closed(port) {
                return StepOutcome::Await;
            }
            return match io.consume_closed(port) {
                Ok(()) => StepOutcome::Complete,
                Err(_) => step_fail(FailureCode::WorkBudgetExhausted, 1),
            };
        };
        if io.consume_fuel(1).is_err() {
            return step_fail(FailureCode::WorkBudgetExhausted, 2);
        }
        let projected = if self.committed_clip {
            conduit_tongues::committed_clip_transcript(input).map(|text| {
                self.output[..text.len()].copy_from_slice(text.as_bytes());
                text.len()
            })
        } else {
            conduit_tongues::project_committed_turn_into(input, &mut self.output)
        };
        let Ok(length) = projected else {
            return step_fail(FailureCode::InvalidInput, 1);
        };
        let text = std::str::from_utf8(&self.output[..length]).expect("projected UTF-8 speech");
        if let Some(utterance) = conduit_text::explicit_utterance_for_name(&self.name, text) {
            let offset = utterance.as_ptr() as usize - text.as_ptr() as usize;
            let length = utterance.len();
            if !io.output_ready_for(port, length as u32) {
                return StepOutcome::Await;
            }
            self.output.copy_within(offset..offset + length, 0);
            self.length = length;
            if io.send_prepared(port, length as u32).is_err() {
                return step_fail(FailureCode::WorkBudgetExhausted, 3);
            }
        }
        if io.consume(port).is_err() {
            return step_fail(FailureCode::WorkBudgetExhausted, 4);
        }
        StepOutcome::Progress
    }
}

const fn step_fail(code: FailureCode, detail: u16) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail })
}

impl RecognitionTextBack {
    pub(super) fn allocation_capacity(&self) -> usize {
        self.address.as_ref().map_or(0, |address| {
            core::mem::size_of::<AddressedProjection>() + address.name.len()
        })
    }
}

fn validate(placement: &PlannedGear) -> Result<(), String> {
    let owned;
    let offer = match placement.kind_id.as_str() {
        conduit_tongues::COMMITTED_TURN_TO_TEXT_KIND => {
            owned = conduit_std_offers::committed_turn_to_text_std_offer();
            &owned
        }
        conduit_tongues::ADDRESSED_TURN_TO_TEXT_KIND => {
            conduit_std_offers::addressed_turn_to_text_std_offer_ref()
        }
        conduit_tongues::ADDRESSED_CLIP_TO_TEXT_KIND => {
            conduit_std_offers::addressed_clip_to_text_std_offer_ref()
        }
        _ => {
            owned = conduit_std_offers::recognition_to_text_std_offer();
            &owned
        }
    };
    if placement.kind_id != offer.kind_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.execution_profile_id.as_str()
            != conduit_std_offers::RECOGNITION_TO_TEXT_STD_PROFILE
        || placement.implementation_id != offer.implementation.implementation_id
        || placement.artifact_id != offer.implementation.artifact_id
        || placement.inputs != offer.inputs
        || placement.outputs != offer.outputs
        || placement.host_calls != offer.host_calls
        || placement.configuration.len() != offer.startup_parameters.len()
    {
        return Err("planned recognition-to-text identity does not match installation".into());
    }
    Ok(())
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    validate(placement)?;
    let addressed = is_addressed(placement);
    Ok(BackBudget {
        value_items: 1,
        value_bytes: conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES as u32,
        host_requests: usize::from(!addressed),
        sign_items: 16,
        maximum_value_bytes: if placement.kind_id.as_str()
            == conduit_tongues::ADDRESSED_CLIP_TO_TEXT_KIND
        {
            conduit_tongues::MAXIMUM_COMMITTED_CLIP_TURN_BYTES
        } else if addressed
            || placement.kind_id.as_str() == conduit_tongues::COMMITTED_TURN_TO_TEXT_KIND
        {
            conduit_tongues::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES as u32
        } else {
            conduit_tongues::RECOGNITION_RESULT_QUEUE_BYTES
        },
    })
}

fn is_addressed(placement: &PlannedGear) -> bool {
    matches!(
        placement.kind_id.as_str(),
        conduit_tongues::ADDRESSED_TURN_TO_TEXT_KIND | conduit_tongues::ADDRESSED_CLIP_TO_TEXT_KIND
    )
}

fn addressed_name(placement: &PlannedGear) -> Result<&str, String> {
    let [field] = placement.configuration.as_slice() else {
        return Err("addressed speech requires its exact name field".into());
    };
    let conduit_core::ConfigurationValue::Text(name) = &field.value else {
        return Err("addressed speech requires a configured name".into());
    };
    if field.key.as_str() != conduit_tongues::TURN_ADDRESS_KEY {
        return Err("addressed speech requires its exact name field".into());
    }
    conduit_text::validate_address_name(name)
        .map_err(|error| format!("addressed speech name: {error:?}"))?;
    Ok(name.as_str())
}

pub(super) fn addressed_backing_bytes(placement: &PlannedGear) -> Result<usize, String> {
    Ok(core::mem::size_of::<AddressedProjection>() + addressed_name(placement)?.len())
}

fn prepare(
    placement: &PlannedGear,
    _values: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    validate(placement)?;
    let address = if is_addressed(placement) {
        Some(Box::new(AddressedProjection {
            name: addressed_name(placement)?.into(),
            committed_clip: placement.kind_id.as_str()
                == conduit_tongues::ADDRESSED_CLIP_TO_TEXT_KIND,
            output: [0; conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES],
            length: 0,
        }))
    } else {
        None
    };
    Ok(InstalledBack::RecognitionText(RecognitionTextBack {
        pending: None,
        next_request: 0,
        emitted: false,
        flow: placement.kind_id.as_str() == conduit_tongues::COMMITTED_TURN_TO_TEXT_KIND,
        address,
    }))
}

#[cfg(test)]
mod funded_test;
