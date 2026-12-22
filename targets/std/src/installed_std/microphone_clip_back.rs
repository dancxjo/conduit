//! Portable microphone clip capture realized through one admitted Host Call.

use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::{CapabilityOffer, PlannedGear};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    BoundedValueRef, Failure, FailureCode, HostCallDisposition, HostCallId, PortId, RequestId,
};

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::MICROPHONE_CLIP_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) static CONVERTED_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) static SEQUENCE_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::MICROPHONE_CLIP_SEQUENCE_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) struct MicrophoneClipBack {
    pending: Option<RequestId>,
    next_request: u16,
    maximum_requests: u16,
    closing_flow: bool,
    emitted: bool,
}

impl<const PORTS: usize> StepBack<PORTS> for MicrophoneClipBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if self.emitted {
            return StepOutcome::Complete;
        }
        if let Some((request, outcome)) = io.host_completion() {
            if self.pending != Some(request) {
                return step_fail(FailureCode::InvalidLifecycle, 5);
            }
            match (outcome.disposition, outcome.output, outcome.failure) {
                (HostCallDisposition::Completed, Some(output), None) => {
                    if !io.output_ready_for(PortId(0), output.value.byte_len) {
                        return StepOutcome::Await;
                    }
                    io.consume_host_completion()
                        .expect("observed microphone capture completion");
                    io.send(PortId(0), output.value)
                        .expect("ready microphone clip output");
                    self.pending = None;
                    self.emitted = !self.closing_flow;
                    StepOutcome::Progress
                }
                (HostCallDisposition::Denied, _, _) => step_fail(FailureCode::HostCallDenied, 2),
                (HostCallDisposition::Cancelled, _, _) => step_fail(FailureCode::Cancelled, 3),
                (_, _, Some(failure)) => StepOutcome::Fail(failure),
                _ => step_fail(FailureCode::HostCallFailed, 4),
            }
        } else if let Some(value) = io.input(PortId(0)) {
            if self.pending.is_some() {
                return step_fail(FailureCode::InvalidLifecycle, 5);
            }
            let Ok(input) = BoundedValueRef::new(value, 16) else {
                return step_fail(FailureCode::InvalidInput, 1);
            };
            if self.next_request == self.maximum_requests {
                return step_fail(FailureCode::WorkBudgetExhausted, 1);
            }
            let request = RequestId(u32::from(self.next_request));
            io.consume(PortId(0))
                .expect("present microphone capture request");
            io.request_host_call(request, HostCallId(0), input)
                .expect("microphone capture Host Call");
            self.next_request += 1;
            self.pending = Some(request);
            StepOutcome::Progress
        } else if self.closing_flow && self.pending.is_none() && io.input_closed(PortId(0)) {
            io.consume_closed(PortId(0))
                .expect("observed capture request closure");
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

impl MicrophoneClipBack {}

fn offer(implementation: &str) -> Result<CapabilityOffer, String> {
    match implementation {
        conduit_std_offers::MICROPHONE_CLIP_IMPLEMENTATION => {
            Ok(conduit_std_offers::microphone_clip_offer())
        }
        conduit_std_offers::CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION => {
            Ok(conduit_std_offers::converted_microphone_clip_offer())
        }
        conduit_std_offers::MICROPHONE_CLIP_SEQUENCE_IMPLEMENTATION => {
            Ok(conduit_std_offers::converted_microphone_clip_sequence_offer())
        }
        _ => Err("unknown microphone implementation".into()),
    }
}

fn validate(placement: &PlannedGear) -> Result<(), String> {
    let offer = offer(placement.implementation_id.as_str())?;
    if placement.kind_id != offer.kind_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.execution_profile_id != offer.implementation.execution_profile_id
        || placement.implementation_id != offer.implementation.implementation_id
        || placement.artifact_id != offer.implementation.artifact_id
        || placement.inputs != offer.inputs
        || placement.outputs != offer.outputs
        || placement.host_calls != offer.host_calls
        || placement.resources.len() != 1
        || placement.authority.len() != 1
        || !placement.configuration.is_empty()
    {
        return Err("planned microphone clip capture does not match std installation".into());
    }
    Ok(())
}

fn request_limit(placement: &PlannedGear) -> u16 {
    if placement.implementation_id.as_str()
        == conduit_std_offers::MICROPHONE_CLIP_SEQUENCE_IMPLEMENTATION
    {
        conduit_semantic_catalog::MAXIMUM_MICROPHONE_CLIP_REQUESTS
    } else {
        1
    }
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    validate(placement)?;
    Ok(BackBudget {
        value_items: 1,
        value_bytes: conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32,
        host_requests: usize::from(request_limit(placement)),
        sign_items: 16 * request_limit(placement),
        maximum_value_bytes: conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32,
    })
}

fn prepare(
    placement: &PlannedGear,
    _values: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    validate(placement)?;
    Ok(InstalledBack::MicrophoneClip(MicrophoneClipBack {
        pending: None,
        next_request: 0,
        maximum_requests: request_limit(placement),
        closing_flow: request_limit(placement) > 1,
        emitted: false,
    }))
}
