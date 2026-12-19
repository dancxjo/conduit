//! Pull one bounded PCM block at a time through the selected capture Host Call.

use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::{ConnectionTrack, PlanFragment, PlannedGear, PortDirection};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    BoundedValueRef, Failure, FailureCode, HostCallDisposition, HostCallId, PortId, RequestId,
    ValueRef, ValueStorage,
};
use conduit_std_offers::MICROPHONE_PCM_BLOCK_BYTES;

pub(super) const RESUME: u8 = 0;
pub(super) const FINISH: u8 = 1;

pub(super) static STOPPABLE_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::STOPPABLE_MICROPHONE_PCM_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) fn validate_fragment(fragment: &PlanFragment) -> Result<(), String> {
    for placement in &fragment.placements {
        if placement.implementation_id.as_str()
            == conduit_std_offers::STOPPABLE_MICROPHONE_PCM_IMPLEMENTATION
        {
            validate_output_capacity(fragment, placement)?;
        }
    }
    Ok(())
}

/// Successful capture emits one full PCM block. A smaller admitted payload
/// would keep the Back waiting on capacity that can never become available.
fn validate_output_capacity(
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum StopPhase {
    Open,
    Requested,
    Cancelling,
    Finishing,
}

pub(super) struct MicrophonePcmBack {
    continuation: ValueRef,
    finish: ValueRef,
    start: (HostCallId, ValueRef),
    stop: StopPhase,
    pending: Option<RequestId>,
    complete: bool,
}

impl<const PORTS: usize> StepBack<PORTS> for MicrophonePcmBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if self.complete {
            return StepOutcome::Complete;
        }
        let stop_port = PortId(0);
        let stop_now = self.stop == StopPhase::Open && io.input(stop_port).is_some();
        if stop_now {
            io.consume(stop_port).expect("present capture stop");
            self.stop = StopPhase::Requested;
            if self.pending.is_none() {
                self.complete = true;
                return StepOutcome::Complete;
            }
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
                    if self.stop == StopPhase::Finishing {
                        return fail(FailureCode::HostCallFailed);
                    }
                    if !io.output_ready_for(PortId(0), output.value.byte_len) {
                        return if stop_now {
                            StepOutcome::Progress
                        } else {
                            StepOutcome::Await
                        };
                    }
                    let marker = if self.stop == StopPhase::Open {
                        self.continuation
                    } else {
                        self.stop = StopPhase::Finishing;
                        self.finish
                    };
                    let continuation =
                        BoundedValueRef::new(marker, 1).expect("prepared capture marker");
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
                (HostCallDisposition::Completed, None, None)
                | (HostCallDisposition::Cancelled, None, None)
                    if matches!(
                        (self.stop, outcome.disposition),
                        (StopPhase::Finishing, HostCallDisposition::Completed)
                            | (StopPhase::Cancelling, HostCallDisposition::Cancelled)
                    ) =>
                {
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
        if let Some(request) = self.pending {
            if self.stop == StopPhase::Requested && io.cancellable_host_call() == Some(request) {
                io.cancel_host_call(request)
                    .expect("dispatched capture stop");
                self.stop = StopPhase::Cancelling;
                return StepOutcome::Progress;
            }
            return if stop_now {
                StepOutcome::Progress
            } else {
                StepOutcome::Await
            };
        }
        let (call, token) = self.start;
        let input = BoundedValueRef::new(token, 0).expect("prepared empty capture token");
        let request = RequestId(0);
        io.request_host_call(request, call, input)
            .expect("admitted capture request");
        self.pending = Some(request);
        StepOutcome::Progress
    }

    fn accepts_input_while_host_call_pending(&self) -> bool {
        self.stop == StopPhase::Open
    }

    fn retains_host_call_input(&self, _: RequestId, value: ValueRef) -> bool {
        value == self.continuation || self.finish == value || self.start.1 == value
    }

    fn cancel(&mut self) {
        self.pending = None;
        self.complete = true;
    }
}

const fn fail(code: FailureCode) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail: 0 })
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    let offer = conduit_std_offers::stoppable_microphone_pcm_offer();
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
        value_items: 7,
        value_bytes: 18 + 2 * MICROPHONE_PCM_BLOCK_BYTES,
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
    let mut store = |bytes| {
        values
            .store(bytes)
            .map_err(|error| format!("store capture marker: {error:?}"))
    };
    let continuation = store(&[RESUME][..])?;
    let finish = store(&[FINISH][..])?;
    let start = (HostCallId(1), store(&[][..])?);
    Ok(InstalledBack::MicrophonePcm(MicrophonePcmBack {
        continuation,
        finish,
        start,
        stop: StopPhase::Open,
        pending: None,
        complete: false,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_kernel::HostCallOutcome;

    #[test]
    fn stop_waits_for_capacity_to_deliver_the_completed_block() {
        let reference = |slot, byte_len| ValueRef {
            slot,
            generation: 1,
            byte_len,
        };
        let request = RequestId(3);
        let finish = reference(2, 1);
        let mut back = MicrophonePcmBack {
            continuation: reference(1, 1),
            finish,
            start: (HostCallId(1), reference(3, 0)),
            stop: StopPhase::Open,
            pending: Some(request),
            complete: false,
        };
        let value = reference(4, MICROPHONE_PCM_BLOCK_BYTES);
        let completion = Some((
            request,
            HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output: Some(BoundedValueRef::new(value, MICROPHONE_PCM_BLOCK_BYTES).unwrap()),
                failure: None,
            },
        ));
        let input = StepInputBytes::test_frame([None], None);
        let mut pressured =
            StepIo::test_frame([Some(reference(5, 0))], [false], [None], completion, 6);
        assert_eq!(back.step(&mut pressured, &input), StepOutcome::Progress);
        assert!(pressured.test_consumed(PortId(0)));
        assert!(!pressured.test_host_completion_consumed());

        let mut ready = StepIo::test_frame(
            [None],
            [false],
            [Some(MICROPHONE_PCM_BLOCK_BYTES)],
            completion,
            6,
        );
        assert_eq!(back.step(&mut ready, &input), StepOutcome::Progress);
        assert_eq!(ready.test_output(PortId(0)), Some(value));
        assert!(ready.test_host_completion_consumed());
        assert_eq!(
            ready
                .test_host_request()
                .map(|(request, _, input)| (request, input.value)),
            Some((RequestId(4), finish))
        );
    }
}
