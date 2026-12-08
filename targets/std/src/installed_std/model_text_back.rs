//! Installed validated projection from a model-derived envelope to bounded text.

use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::{PlannedGear, PortDescriptor, PortDirection, PortTemporal};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    BoundedValueRef, Failure, FailureCode, HostCallDisposition, HostCallId, PortId, RequestId,
};

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::MODEL_RESULT_TO_TEXT_STD_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) struct ModelTextBack {
    pending: Option<RequestId>,
    next_request: u32,
    emitted: bool,
    flow: bool,
    recoverable_result_flow: bool,
    maximum_input_bytes: u32,
}

impl<const PORTS: usize> StepBack<PORTS> for ModelTextBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if self.emitted && !self.flow {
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
                    io.consume_host_completion()
                        .expect("observed model-text Host Call completion");
                    io.send(PortId(0), output.value)
                        .expect("ready model-text output");
                    self.pending = None;
                    self.emitted = true;
                    StepOutcome::Progress
                }
                (HostCallDisposition::Completed, None, None) if self.recoverable_result_flow => {
                    io.consume_host_completion()
                        .expect("observed provider-loss projection");
                    self.pending = None;
                    StepOutcome::Progress
                }
                (HostCallDisposition::Denied, _, _) => step_fail(FailureCode::HostCallDenied, 2),
                (HostCallDisposition::Cancelled, _, _) => step_fail(FailureCode::Cancelled, 3),
                (HostCallDisposition::Failed, _, _) => {
                    StepOutcome::Fail(outcome.failure.unwrap_or(Failure {
                        code: FailureCode::HostCallFailed,
                        detail: 4,
                    }))
                }
                _ => step_fail(FailureCode::InvalidLifecycle, 5),
            }
        } else if let Some(value) = io.input(PortId(0)) {
            if self.pending.is_some() || (!self.flow && self.emitted) {
                return step_fail(FailureCode::InvalidLifecycle, 6);
            }
            let Ok(input) = BoundedValueRef::new(value, self.maximum_input_bytes) else {
                return step_fail(FailureCode::InvalidInput, 1);
            };
            let request = RequestId(self.next_request);
            let Some(next) = self.next_request.checked_add(1) else {
                return step_fail(FailureCode::StorageExhausted, 1);
            };
            io.consume(PortId(0)).expect("present model result input");
            io.request_host_call(request, HostCallId(0), input)
                .expect("model-text projection Host Call");
            self.next_request = next;
            self.pending = Some(request);
            StepOutcome::Progress
        } else if self.flow && io.input_closed(PortId(0)) && self.pending.is_none() {
            io.consume_closed(PortId(0))
                .expect("observed model result closure");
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

impl ModelTextBack {}

fn selected_offer(placement: &PlannedGear) -> conduit_core::CapabilityOffer {
    match placement.kind_id.as_str() {
        conduit_ai::GENERATED_CHUNK_TO_TEXT_KIND => {
            conduit_std_offers::generated_chunk_to_text_std_offer()
        }
        _ => conduit_std_offers::model_result_to_text_std_offer(),
    }
}

fn validate_flow(placement: &PlannedGear) -> Result<(u32, u32), String> {
    let port_matches = |port: &PortDescriptor, name, value_kind, direction| {
        port.port_id.as_str() == name
            && port.value_kind.as_str() == value_kind
            && port.direction == direction
            && port.temporal == (PortTemporal::Flow { closes: true })
            && port.abnormal_kind.is_none()
    };
    let input = conduit_ai::MAXIMUM_MODEL_RESULT_ENVELOPE_BYTES;
    let output = conduit_ai::MAXIMUM_MODEL_TEXT_BYTES;
    if placement.kind_contract_revision.as_str() != conduit_ai::MODEL_RESULT_FLOW_TO_TEXT_REVISION
        || !matches!(placement.inputs.as_slice(), [port] if port_matches(
            port, "result", conduit_ai::GENERATED_RESULT_VALUE_KIND, PortDirection::Input,
        ))
        || !matches!(placement.outputs.as_slice(), [port] if port_matches(
            port, "text", conduit_ai::TEXT_VALUE_KIND, PortDirection::Output,
        ))
        || !matches!(placement.host_calls.as_slice(), [call]
            if call.contract_id.as_str() == conduit_std_offers::MODEL_RESULT_TO_TEXT_OPERATION
            && call.target_kind.as_ref().map(|kind| kind.as_str())
                == Some(conduit_ai::MODEL_RESULT_FLOW_TO_TEXT_KIND)
            && call.maximum_in_flight == 1
            && call.maximum_input_bytes == input
            && call.maximum_output_bytes == output)
    {
        return Err("planned model-text Flow does not match its exact Fore and Host Call".into());
    }
    Ok((input, output))
}

fn validated_bounds(placement: &PlannedGear) -> Result<(u32, u32), String> {
    if placement.execution_profile_id.as_str()
        != conduit_std_offers::MODEL_RESULT_TO_TEXT_STD_PROFILE
        || placement.implementation_id.as_str()
            != conduit_std_offers::MODEL_RESULT_TO_TEXT_STD_IMPLEMENTATION
        || placement.artifact_id.as_str() != conduit_std_offers::MODEL_RESULT_TO_TEXT_STD_ARTIFACT
        || !placement.configuration.is_empty()
    {
        return Err("planned model-text projection identity does not match installation".into());
    }
    if placement.kind_id.as_str() == conduit_ai::MODEL_RESULT_FLOW_TO_TEXT_KIND {
        return validate_flow(placement);
    }
    let offer = selected_offer(placement);
    if placement.kind_id != offer.kind_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.inputs != offer.inputs
        || placement.outputs != offer.outputs
        || placement.host_calls != offer.host_calls
    {
        return Err("planned model-text projection identity does not match installation".into());
    }
    Ok((
        offer.host_calls[0].maximum_input_bytes,
        offer.host_calls[0].maximum_output_bytes,
    ))
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    let (input, output) = validated_bounds(placement)?;
    let streaming_chunks = placement.kind_id.as_str() == conduit_ai::GENERATED_CHUNK_TO_TEXT_KIND;
    Ok(BackBudget {
        value_items: if streaming_chunks {
            conduit_ai::MAXIMUM_GENERATED_TEXT_IN_FLIGHT_ITEMS.saturating_mul(2)
        } else {
            2
        },
        value_bytes: input.saturating_add(output),
        host_requests: if streaming_chunks {
            conduit_ai::MAXIMUM_GENERATED_TEXT_CHUNKS as usize
        } else {
            1
        },
        sign_items: 32,
        maximum_value_bytes: input.max(output),
    })
}

fn prepare(
    placement: &PlannedGear,
    _values: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    let (maximum_input_bytes, _) = validated_bounds(placement)?;
    Ok(InstalledBack::ModelText(ModelTextBack {
        pending: None,
        next_request: 0,
        emitted: false,
        flow: matches!(
            placement.kind_id.as_str(),
            conduit_ai::MODEL_RESULT_FLOW_TO_TEXT_KIND | conduit_ai::GENERATED_CHUNK_TO_TEXT_KIND
        ),
        recoverable_result_flow: placement.kind_id.as_str()
            == conduit_ai::MODEL_RESULT_FLOW_TO_TEXT_KIND,
        maximum_input_bytes,
    }))
}
