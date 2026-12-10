//! Pull one bounded PCM block at a time through the selected capture Host Call.

use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::{ConnectionTrack, PlanFragment, PlannedGear, PortDirection};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    BoundedValueRef, Failure, FailureCode, HostCallDisposition, HostCallId, PortId, RequestId,
    ValueRef, ValueStorage,
};
use conduit_std_offers::MICROPHONE_PCM_BLOCK_BYTES;

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::MICROPHONE_PCM_IMPLEMENTATION,
    budget,
    prepare,
};

/// Successful capture emits one full PCM block. A smaller admitted payload
/// would keep the Back waiting on capacity that can never become available.
pub(super) fn validate_output_capacity(
    fragment: &PlanFragment,
    placement: &PlannedGear,
) -> Result<(), String> {
    for cord in &fragment.connections {
        if cord.source_placement_id == placement.placement_id
            && cord.source_port_id.as_str() == "pcm"
            && cord.track == ConnectionTrack::Payload
            && cord.byte_capacity < MICROPHONE_PCM_BLOCK_BYTES
        {
            return Err(format!(
                "standing microphone PCM Cord {} needs at least {} bytes, planned {}",
                cord.connection_id.as_str(),
                MICROPHONE_PCM_BLOCK_BYTES,
                cord.byte_capacity,
            ));
        }
    }
    for fore in &fragment.fore_ports {
        if fore.placement_id == placement.placement_id
            && fore.gear_port_id.as_str() == "pcm"
            && fore.direction == PortDirection::Output
            && fore.track == ConnectionTrack::Payload
            && fore.byte_capacity < MICROPHONE_PCM_BLOCK_BYTES
        {
            return Err(format!(
                "standing microphone PCM Fore {} needs at least {} bytes, planned {}",
                fore.front_port_id.as_str(),
                MICROPHONE_PCM_BLOCK_BYTES,
                fore.byte_capacity,
            ));
        }
    }
    Ok(())
}

pub(super) struct MicrophonePcmBack {
    continuation: ValueRef,
    pending: Option<RequestId>,
    complete: bool,
}

impl<const PORTS: usize> StepBack<PORTS> for MicrophonePcmBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if self.complete {
            return StepOutcome::Complete;
        }
        if let Some((request, outcome)) = io.host_completion() {
            if self.pending != Some(request) {
                return fail(FailureCode::InvalidLifecycle);
            }
            return match (outcome.disposition, outcome.output, outcome.failure) {
                (HostCallDisposition::Completed, Some(output), None) => {
                    if output.admitted_bytes != MICROPHONE_PCM_BLOCK_BYTES {
                        return fail(FailureCode::HostCallFailed);
                    }
                    if !io.output_ready_for(PortId(0), output.value.byte_len) {
                        return StepOutcome::Await;
                    }
                    let continuation = BoundedValueRef::new(self.continuation, 1)
                        .expect("prepared capture marker");
                    let Some(next) = request.0.checked_add(1).map(RequestId) else {
                        return fail(FailureCode::IdentityCapacityExhausted);
                    };
                    io.consume_host_completion()
                        .expect("observed capture completion");
                    io.send(PortId(0), output.value).expect("ready PCM output");
                    io.request_host_call(next, HostCallId(0), continuation)
                        .expect("admitted capture continuation");
                    self.pending = Some(next);
                    StepOutcome::Progress
                }
                (HostCallDisposition::Completed, None, None) => {
                    io.consume_host_completion().expect("observed capture end");
                    self.pending = None;
                    self.complete = true;
                    StepOutcome::Complete
                }
                (_, _, Some(failure)) => StepOutcome::Fail(failure),
                (HostCallDisposition::Denied, _, _) => fail(FailureCode::HostCallDenied),
                (HostCallDisposition::Cancelled, _, _) => fail(FailureCode::Cancelled),
                _ => fail(FailureCode::HostCallFailed),
            };
        }
        if self.pending.is_some() {
            return StepOutcome::Await;
        }
        let Some(value) = io.input(PortId(0)) else {
            return StepOutcome::Await;
        };
        let Ok(input) = BoundedValueRef::new(value, 16) else {
            return fail(FailureCode::InvalidInput);
        };
        io.consume(PortId(0)).expect("present capture request");
        let request = RequestId(0);
        io.request_host_call(request, HostCallId(0), input)
            .expect("admitted capture request");
        self.pending = Some(request);
        StepOutcome::Progress
    }

    fn retains_host_call_input(&self, _: RequestId, value: ValueRef) -> bool {
        value == self.continuation
    }

    fn cancel(&mut self) {
        self.pending = None;
        self.complete = true;
    }
}

const fn fail(code: FailureCode) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail: 0 })
}

pub(super) fn require_live_for_standing_capture(
    fragment: &conduit_core::PlanFragment,
) -> Result<(), String> {
    if fragment.completion_policy != conduit_core::PlanCompletionPolicy::Live
        && fragment.placements.iter().any(|gear| {
            gear.kind_id.as_str() == conduit_semantic_catalog::MICROPHONE_STANDING_PCM_SOURCE_KIND
        })
    {
        return Err("standing microphone capture requires a live Play".into());
    }
    Ok(())
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    let offer = conduit_std_offers::standing_microphone_pcm_offer();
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
        return Err("planned microphone PCM capture does not match std installation".into());
    }
    Ok(BackBudget {
        value_items: 4,
        value_bytes: 17 + 2 * MICROPHONE_PCM_BLOCK_BYTES,
        host_requests: 1,
        sign_items: 16,
        maximum_value_bytes: MICROPHONE_PCM_BLOCK_BYTES,
    })
}

fn prepare(
    placement: &PlannedGear,
    values: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    budget(placement)?;
    let continuation = values
        .store(&[super::microphone_host::pcm::RESUME])
        .map_err(|error| format!("store capture marker: {error:?}"))?;
    Ok(InstalledBack::MicrophonePcm(MicrophonePcmBack {
        continuation,
        pending: None,
        complete: false,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_kernel::HostCallOutcome;

    #[test]
    fn provider_end_completes_capture_without_another_call() {
        let request = RequestId(3);
        let mut back = MicrophonePcmBack {
            continuation: ValueRef {
                slot: 1,
                generation: 1,
                byte_len: 1,
            },
            pending: Some(request),
            complete: false,
        };
        let mut io = StepIo::test_frame(
            [None],
            [false],
            [None],
            Some((
                request,
                HostCallOutcome {
                    disposition: HostCallDisposition::Completed,
                    output: None,
                    failure: None,
                },
            )),
            1,
        );

        assert_eq!(
            back.step(&mut io, &StepInputBytes::test_frame([None], None)),
            StepOutcome::Complete
        );
        assert!(io.test_host_completion_consumed());
        assert!(io.test_host_request().is_none());
        assert_eq!(back.pending, None);
        assert!(back.complete);
    }
}
