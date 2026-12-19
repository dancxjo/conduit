//! Keep at most one exact Face occurrence outstanding for the standing Mask.
use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::PlannedGear;
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    BoundedValueRef, Failure, FailureCode, HostCallDisposition, HostCallId, HostedValueStore,
    PortId, RequestId,
};

const PORT: PortId = PortId(0);
const CALL: HostCallId = HostCallId(0);
const MAXIMUM_BYTES: u32 = conduit_face::MAX_RENDERER_VALUE_BYTES;

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::STANDING_SPOKEN_SHOW_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) struct StandingSpokenShowBack {
    next: u32,
    pending: Option<RequestId>,
}

impl<const PORTS: usize> StepBack<PORTS> for StandingSpokenShowBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if let Some(request) = self.pending {
            let Some((actual, outcome)) = io.host_completion() else {
                return StepOutcome::Await;
            };
            if request != actual {
                return fail(FailureCode::InvalidLifecycle);
            }
            let output = match (outcome.disposition, outcome.output, outcome.failure) {
                (HostCallDisposition::Completed, Some(output), None) => output.value,
                (HostCallDisposition::Cancelled, _, _) => return fail(FailureCode::Cancelled),
                (_, _, Some(failure)) => return StepOutcome::Fail(failure),
                _ => return fail(FailureCode::HostCallFailed),
            };
            if !io.output_ready_for(PORT, output.byte_len) {
                return StepOutcome::Await;
            }
            io.consume_host_completion()
                .expect("present Show completion");
            io.send(PORT, output).expect("observed Show Flow credit");
            self.pending = None;
            return StepOutcome::Progress;
        }
        if let Some(input) = io.input(PORT) {
            let Ok(input) = BoundedValueRef::new(input, MAXIMUM_BYTES) else {
                return fail(FailureCode::InvalidInput);
            };
            let Some(next) = self.next.checked_add(1) else {
                return fail(FailureCode::IdentityCapacityExhausted);
            };
            let request = RequestId(self.next);
            io.consume(PORT).expect("present standing Face");
            io.request_host_call(request, CALL, input)
                .expect("planned Show call");
            self.next = next;
            self.pending = Some(request);
            return StepOutcome::Progress;
        }
        if io.input_closed(PORT) {
            io.consume_closed(PORT).expect("standing Face Flow closed");
            return StepOutcome::Complete;
        }
        StepOutcome::Await
    }
}

fn fail(code: FailureCode) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail: 0 })
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    let offer = conduit_std_offers::standing_spoken_show_offer();
    if placement.kind_id != offer.kind_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.implementation_id != offer.implementation.implementation_id
        || placement.execution_profile_id != offer.implementation.execution_profile_id
        || placement.artifact_id != offer.implementation.artifact_id
        || placement.semantic_contract != offer.semantic_contract
        || placement.inputs != offer.inputs
        || placement.outputs != offer.outputs
        || placement.host_calls != offer.host_calls
        || placement.configuration.len() != 1
        || conduit_core::face_data_label(&placement.configuration).is_err()
        || !placement.resources.is_empty()
        || !placement.authority.is_empty()
    {
        return Err("standing spoken Show differs from its exact installed Back".into());
    }
    Ok(BackBudget {
        value_items: 2,
        value_bytes: 2 * MAXIMUM_BYTES,
        maximum_value_bytes: MAXIMUM_BYTES,
        host_requests: 1,
        sign_items: 16,
    })
}

fn prepare(placement: &PlannedGear, _: &mut HostedValueStore) -> Result<InstalledBack, String> {
    budget(placement)?;
    Ok(InstalledBack::StandingSpokenShow(StandingSpokenShowBack {
        next: 0,
        pending: None,
    }))
}
