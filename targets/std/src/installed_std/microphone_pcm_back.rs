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

pub(super) static STOPPABLE_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::STOPPABLE_MICROPHONE_PCM_IMPLEMENTATION,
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum StopPhase {
    Open,
    Requested,
    Cancelling,
    Finishing,
}

pub(super) struct MicrophonePcmBack {
    continuation: ValueRef,
    finish: Option<ValueRef>,
    start: Option<(HostCallId, ValueRef)>,
    stop: StopPhase,
    pending: Option<RequestId>,
    complete: bool,
}

impl<const PORTS: usize> StepBack<PORTS> for MicrophonePcmBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if self.complete {
            return StepOutcome::Complete;
        }
        let stop_port = if self.start.is_some() {
            PortId(0)
        } else {
            PortId(1)
        };
        let stop_now =
            self.finish.is_some() && self.stop == StopPhase::Open && io.input(stop_port).is_some();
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
                    let marker = if self.stop == StopPhase::Open {
                        if !io.output_ready_for(PortId(0), output.value.byte_len) {
                            return StepOutcome::Await;
                        }
                        self.continuation
                    } else {
                        self.stop = StopPhase::Finishing;
                        self.finish.expect("prepared capture finish marker")
                    };
                    let continuation =
                        BoundedValueRef::new(marker, 1).expect("prepared capture marker");
                    let Some(next) = request.0.checked_add(1).map(RequestId) else {
                        return fail(FailureCode::IdentityCapacityExhausted);
                    };
                    io.consume_host_completion()
                        .expect("observed capture completion");
                    if self.stop == StopPhase::Open {
                        io.send(PortId(0), output.value).expect("ready PCM output");
                    }
                    io.request_host_call(next, HostCallId(0), continuation)
                        .expect("admitted capture continuation");
                    self.pending = Some(next);
                    StepOutcome::Progress
                }
                (HostCallDisposition::Completed, None, None)
                | (HostCallDisposition::Cancelled, None, None)
                    if outcome.disposition == HostCallDisposition::Completed
                        || self.stop == StopPhase::Cancelling =>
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
        let (call, input) = if let Some((call, token)) = self.start {
            (
                call,
                BoundedValueRef::new(token, 0).expect("prepared empty capture token"),
            )
        } else {
            let Some(value) = io.input(PortId(0)) else {
                return StepOutcome::Await;
            };
            let Ok(input) = BoundedValueRef::new(value, 16) else {
                return fail(FailureCode::InvalidInput);
            };
            io.consume(PortId(0)).expect("present capture request");
            (HostCallId(0), input)
        };
        let request = RequestId(0);
        io.request_host_call(request, call, input)
            .expect("admitted capture request");
        self.pending = Some(request);
        StepOutcome::Progress
    }

    fn accepts_input_while_host_call_pending(&self) -> bool {
        self.finish.is_some() && self.stop == StopPhase::Open
    }

    fn retains_host_call_input(&self, _: RequestId, value: ValueRef) -> bool {
        value == self.continuation
            || self.finish == Some(value)
            || self.start.is_some_and(|(_, token)| value == token)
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
    let stopping = placement.implementation_id.as_str()
        == conduit_std_offers::STOPPABLE_MICROPHONE_PCM_IMPLEMENTATION;
    let offer = if stopping {
        conduit_std_offers::stoppable_microphone_pcm_offer()
    } else {
        conduit_std_offers::standing_microphone_pcm_offer()
    };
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
        value_items: 4 + if stopping { 3 } else { 0 },
        value_bytes: 17 + u32::from(stopping) + 2 * MICROPHONE_PCM_BLOCK_BYTES,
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
    let finish = if placement.implementation_id.as_str()
        == conduit_std_offers::STOPPABLE_MICROPHONE_PCM_IMPLEMENTATION
    {
        Some(
            values
                .store(&[super::microphone_host::pcm::FINISH])
                .map_err(|error| format!("store capture finish marker: {error:?}"))?,
        )
    } else {
        None
    };
    let start = if finish.is_some() {
        let call = placement
            .host_calls
            .iter()
            .position(|call| {
                call.contract_id.as_str() == conduit_std_offers::START_MICROPHONE_PCM_OPERATION
            })
            .ok_or("stoppable capture has no admitted start call")?;
        Some((
            HostCallId(call as u16),
            values
                .store(&[])
                .map_err(|error| format!("store capture start token: {error:?}"))?,
        ))
    } else {
        None
    };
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
    fn provider_end_completes_capture_without_another_call() {
        let request = RequestId(3);
        let mut back = MicrophonePcmBack {
            continuation: ValueRef {
                slot: 1,
                generation: 1,
                byte_len: 1,
            },
            finish: None,
            start: None,
            stop: StopPhase::Open,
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

    #[test]
    fn stop_releases_staged_capture_even_when_pcm_cord_is_full() {
        let reference = |slot, byte_len| ValueRef {
            slot,
            generation: 1,
            byte_len,
        };
        let request = RequestId(3);
        let finish = reference(2, 1);
        let mut back = MicrophonePcmBack {
            continuation: reference(1, 1),
            finish: Some(finish),
            start: None,
            stop: StopPhase::Open,
            pending: Some(request),
            complete: false,
        };
        let output = BoundedValueRef::new(
            reference(3, MICROPHONE_PCM_BLOCK_BYTES),
            MICROPHONE_PCM_BLOCK_BYTES,
        )
        .unwrap();
        let mut io = StepIo::test_frame(
            [None, Some(reference(4, 0))],
            [false; 2],
            [None; 2],
            Some((
                request,
                HostCallOutcome {
                    disposition: HostCallDisposition::Completed,
                    output: Some(output),
                    failure: None,
                },
            )),
            4,
        );

        assert_eq!(
            back.step(&mut io, &StepInputBytes::test_frame([None; 2], None)),
            StepOutcome::Progress
        );
        assert!(io.test_consumed(PortId(1)));
        assert_eq!(io.test_output(PortId(0)), None);
        assert!(io.test_host_completion_consumed());
        assert_eq!(
            io.test_host_request()
                .map(|(request, _, input)| (request, input.value)),
            Some((RequestId(4), finish))
        );
    }

    #[test]
    fn dispatched_capture_stop_waits_for_its_cancellation_receipt() {
        let request = RequestId(3);
        let reference = |slot, byte_len| ValueRef {
            slot,
            generation: 1,
            byte_len,
        };
        let mut back = MicrophonePcmBack {
            continuation: reference(1, 1),
            finish: Some(reference(2, 1)),
            start: None,
            stop: StopPhase::Open,
            pending: Some(request),
            complete: false,
        };
        let mut stop = StepIo::test_frame(
            [None, Some(reference(3, 0))],
            [false; 2],
            [None; 2],
            None,
            4,
        )
        .test_with_cancellable_host_call(request);
        let input = StepInputBytes::test_frame([None; 2], None);
        assert_eq!(back.step(&mut stop, &input), StepOutcome::Progress);
        assert_eq!(stop.test_host_cancellation(), Some(request));
        assert!(!back.complete);

        let mut receipt = StepIo::test_frame(
            [None; 2],
            [false; 2],
            [None; 2],
            Some((
                request,
                HostCallOutcome {
                    disposition: HostCallDisposition::Cancelled,
                    output: None,
                    failure: None,
                },
            )),
            4,
        );
        assert_eq!(back.step(&mut receipt, &input), StepOutcome::Complete);
        assert!(receipt.test_host_completion_consumed());
        assert!(receipt.test_host_request().is_none());
    }
}

#[cfg(test)]
#[path = "microphone_pcm_stop_cord_test.rs"]
mod stop_cord_test;
