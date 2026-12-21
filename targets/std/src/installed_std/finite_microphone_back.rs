//! Pull a finite PCM Flow through exact admitted microphone Host Calls.
use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::{ConnectionTrack, PlanFragment, PlannedGear, PortDirection};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    BoundedValueRef, Failure, FailureCode, HostCallDisposition, HostCallId, PortId, RequestId,
    ValueRef, ValueStorage,
};
use conduit_std_offers::FINITE_MICROPHONE_PCM_BLOCK_BYTES;

pub(super) const CONTINUE_CAPTURE: &[u8] = b"next";

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::FINITE_MICROPHONE_PCM_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) static CONVERTED_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::CONVERTED_FINITE_MICROPHONE_PCM_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) struct FiniteMicrophoneBack {
    continuation: ValueRef,
    pending: Option<RequestId>,
}

impl<const PORTS: usize> StepBack<PORTS> for FiniteMicrophoneBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        let port = PortId(0);
        let call = HostCallId(0);
        if let Some((request, result)) = io.host_completion() {
            if self.pending != Some(request) {
                return fail(FailureCode::InvalidLifecycle);
            }
            match (result.disposition, result.output, result.failure) {
                (HostCallDisposition::Completed, Some(output), None) => {
                    let bytes = output.value.byte_len;
                    let minimum = conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN as u32 + 2;
                    if !(minimum..=FINITE_MICROPHONE_PCM_BLOCK_BYTES).contains(&bytes) {
                        return fail(FailureCode::HostCallFailed);
                    }
                    if !io.output_ready_for(port, bytes) {
                        return StepOutcome::Await;
                    }
                    let Some(next) = request.0.checked_add(1).map(RequestId) else {
                        return fail(FailureCode::IdentityCapacityExhausted);
                    };
                    let input = BoundedValueRef::new(self.continuation, 16)
                        .expect("prepared finite capture continuation");
                    io.consume_host_completion()
                        .expect("observed finite capture completion");
                    io.send(port, output.value).expect("ready PCM output");
                    io.request_host_call(next, call, input)
                        .expect("admitted finite capture continuation");
                    self.pending = Some(next);
                    StepOutcome::Progress
                }
                (HostCallDisposition::Completed, None, None) if request != RequestId(0) => {
                    io.consume_host_completion()
                        .expect("observed finite capture end");
                    self.pending = None;
                    StepOutcome::Complete
                }
                (HostCallDisposition::Cancelled, _, _) => fail(FailureCode::Cancelled),
                (HostCallDisposition::Denied, _, _) => fail(FailureCode::HostCallDenied),
                (_, _, Some(failure)) => StepOutcome::Fail(failure),
                _ => fail(FailureCode::HostCallFailed),
            }
        } else if self.pending.is_some() {
            StepOutcome::Await
        } else if let Some(value) = io.input(port) {
            let Ok(input) = BoundedValueRef::new(value, 16) else {
                return fail(FailureCode::InvalidInput);
            };
            // A request is retained until the selected Host Call accepts it.
            io.consume(port).expect("present finite capture request");
            let request = RequestId(0);
            io.request_host_call(request, call, input)
                .expect("admitted finite capture request");
            self.pending = Some(request);
            StepOutcome::Progress
        } else if io.input_closed(port) {
            io.consume_closed(port)
                .expect("present capture request close");
            StepOutcome::Complete
        } else {
            StepOutcome::Await
        }
    }

    fn retains_host_call_input(&self, _: RequestId, value: ValueRef) -> bool {
        value == self.continuation
    }

    fn cancel(&mut self) {
        self.pending = None;
    }
}

/// Reject Cords that could never accept a complete block from this Back.
pub(super) fn validate_fragment(fragment: &PlanFragment) -> Result<(), String> {
    for placement in &fragment.placements {
        if !matches!(
            placement.implementation_id.as_str(),
            conduit_std_offers::FINITE_MICROPHONE_PCM_IMPLEMENTATION
                | conduit_std_offers::CONVERTED_FINITE_MICROPHONE_PCM_IMPLEMENTATION
        ) {
            continue;
        }
        for cord in &fragment.connections {
            if cord.source_placement_id == placement.placement_id
                && cord.source_port_id.as_str() == "pcm"
                && cord.track == ConnectionTrack::Payload
                && cord.byte_capacity < FINITE_MICROPHONE_PCM_BLOCK_BYTES
            {
                return Err(format!(
                    "finite microphone Cord {} requires {FINITE_MICROPHONE_PCM_BLOCK_BYTES} bytes",
                    cord.connection_id.as_str()
                ));
            }
        }
        for fore in &fragment.fore_ports {
            if fore.placement_id == placement.placement_id
                && fore.gear_port_id.as_str() == "pcm"
                && fore.direction == PortDirection::Output
                && fore.track == ConnectionTrack::Payload
                && fore.byte_capacity < FINITE_MICROPHONE_PCM_BLOCK_BYTES
            {
                return Err(format!(
                    "finite microphone Fore {} requires {FINITE_MICROPHONE_PCM_BLOCK_BYTES} bytes",
                    fore.front_port_id.as_str()
                ));
            }
        }
    }
    Ok(())
}

fn fail(code: FailureCode) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail: 0 })
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    let offer = match placement.implementation_id.as_str() {
        conduit_std_offers::FINITE_MICROPHONE_PCM_IMPLEMENTATION => {
            conduit_std_offers::finite_microphone_pcm_offer()
        }
        conduit_std_offers::CONVERTED_FINITE_MICROPHONE_PCM_IMPLEMENTATION => {
            conduit_std_offers::converted_finite_microphone_pcm_offer()
        }
        _ => return Err("unknown finite microphone PCM implementation".into()),
    };
    if placement.kind_id != offer.kind_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.execution_profile_id != offer.implementation.execution_profile_id
        || placement.artifact_id != offer.implementation.artifact_id
        || placement.inputs != offer.inputs
        || placement.outputs != offer.outputs
        || placement.host_calls != offer.host_calls
        || placement.resources.len() != 1
        || placement.authority.len() != 1
        || placement.semantic_contract != offer.semantic_contract
        || placement.limits != offer.limits
        || !placement.configuration.is_empty()
    {
        return Err("planned finite microphone PCM differs from the installed contract".into());
    }
    let total_frames = crate::hosted_microphone::MAXIMUM_CAPTURE_MILLISECONDS
        * (crate::hosted_microphone::SAMPLE_RATE_HZ / 1000);
    let blocks = total_frames.div_ceil(u32::from(
        conduit_std_offers::FINITE_MICROPHONE_PCM_BLOCK_FRAMES,
    ));
    let sign_items = u16::try_from(6 * (blocks + 1) + 8)
        .map_err(|_| "finite microphone Sign capacity overflow")?;
    Ok(BackBudget {
        value_items: 4,
        value_bytes: 16 + CONTINUE_CAPTURE.len() as u32 + 2 * FINITE_MICROPHONE_PCM_BLOCK_BYTES,
        host_requests: 1,
        sign_items,
        maximum_value_bytes: FINITE_MICROPHONE_PCM_BLOCK_BYTES,
    })
}

fn prepare(
    placement: &PlannedGear,
    values: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    budget(placement)?;
    let continuation = values
        .store(CONTINUE_CAPTURE)
        .map_err(|error| format!("reserve finite microphone continuation: {error:?}"))?;
    Ok(InstalledBack::FiniteMicrophone(FiniteMicrophoneBack {
        continuation,
        pending: None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_kernel::HostCallOutcome;

    fn value(slot: u16, byte_len: u32) -> ValueRef {
        ValueRef {
            slot,
            generation: 1,
            byte_len,
        }
    }

    #[test]
    fn finite_mic_holds_exact_completion_until_full_pcm_byte_credit() {
        let marker = value(0, CONTINUE_CAPTURE.len() as u32);
        let request = RequestId(1);
        let pcm = value(1, FINITE_MICROPHONE_PCM_BLOCK_BYTES - 2);
        let completion = Some((
            request,
            HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output: Some(BoundedValueRef::new(pcm, FINITE_MICROPHONE_PCM_BLOCK_BYTES).unwrap()),
                failure: None,
            },
        ));
        let mut back = FiniteMicrophoneBack {
            continuation: marker,
            pending: Some(request),
        };
        let data = StepInputBytes::test_frame([None], None);
        let mut pressured =
            StepIo::<1>::test_frame([None], [false], [Some(pcm.byte_len - 1)], completion, 16);
        assert_eq!(back.step(&mut pressured, &data), StepOutcome::Await);
        assert_eq!(back.pending, Some(request));
        let mut ready =
            StepIo::<1>::test_frame([None], [false], [Some(pcm.byte_len)], completion, 16);
        assert_eq!(back.step(&mut ready, &data), StepOutcome::Progress);
        assert_eq!(back.pending, Some(RequestId(2)));
        assert!(StepBack::<1>::retains_host_call_input(
            &back,
            RequestId(2),
            marker
        ));
    }

    #[test]
    fn finite_mic_distinguishes_an_empty_realization_from_normal_flow_end() {
        let mut back = FiniteMicrophoneBack {
            continuation: value(0, CONTINUE_CAPTURE.len() as u32),
            pending: Some(RequestId(0)),
        };
        let data = StepInputBytes::test_frame([None], None);
        for (request, expected) in [
            (RequestId(0), fail(FailureCode::HostCallFailed)),
            (RequestId(1), StepOutcome::Complete),
        ] {
            back.pending = Some(request);
            let completion = Some((
                request,
                HostCallOutcome {
                    disposition: HostCallDisposition::Completed,
                    output: None,
                    failure: None,
                },
            ));
            let mut frame = StepIo::<1>::test_frame([None], [false], [None], completion, 16);
            assert_eq!(back.step(&mut frame, &data), expected);
        }
    }
}
