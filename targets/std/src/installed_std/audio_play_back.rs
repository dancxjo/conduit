use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::{CapabilityOffer, PlannedGear, PortDirection};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    BoundedValueRef, Failure, FailureCode, HostCallDisposition, HostCallId, HostedValueStore,
    PortId, RequestId, ValueRef, ValueStorage,
};

pub(super) const DRAIN_MARKER: [u8; 1] = [0xff];
pub(super) const HOST_CALL: &str = conduit_std_offers::AUDIO_PLAY_ALSA_HW_OPERATION;

pub(super) static AUDIO_PLAY_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::AUDIO_PLAY_ALSA_HW_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) static OBSERVED_REPLY_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::AUDIO_OBSERVED_REPLY_PLAY_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) fn supports(placement: &PlannedGear) -> bool {
    matches!(
        placement.implementation_id.as_str(),
        conduit_std_offers::AUDIO_PLAY_ALSA_HW_IMPLEMENTATION
            | conduit_std_offers::AUDIO_OBSERVED_REPLY_PLAY_IMPLEMENTATION
    )
}

pub(super) fn supports_call(contract: &str) -> bool {
    matches!(
        contract,
        HOST_CALL | conduit_std_offers::AUDIO_OBSERVED_REPLY_PLAY_OPERATION
    )
}

fn observed(placement: &PlannedGear) -> bool {
    placement.implementation_id.as_str()
        == conduit_std_offers::AUDIO_OBSERVED_REPLY_PLAY_IMPLEMENTATION
}

fn maximum_input(placement: &PlannedGear) -> u32 {
    if observed(placement) {
        conduit_semantic_catalog::AUDIO_OBSERVED_REPLY_INPUT_BYTES
    } else {
        conduit_semantic_catalog::AUDIO_PLAY_ALSA_PCM_BLOCK_BYTES
    }
}

pub(super) struct AudioPlayBack {
    observed: bool,
    maximum_input: u32,
    work: super::audio_stream_budget::AudioStreamBudget,
    pending: Option<RequestId>,
    next_request: u32,
    drain_marker: ValueRef,
    draining: bool,
    closed: bool,
}

impl<const PORTS: usize> StepBack<PORTS> for AudioPlayBack {
    fn step(
        &mut self,
        io: &mut StepIo<PORTS>,
        input_bytes: &StepInputBytes<'_, PORTS>,
    ) -> StepOutcome {
        if let Some((request, outcome)) = io.host_completion() {
            if self.pending != Some(request) {
                return step_fail(60);
            }
            if let Some(failure) = outcome.failure {
                return StepOutcome::Fail(failure);
            }
            if outcome.disposition != HostCallDisposition::Completed {
                return step_fail(61);
            }
            if let Some(output) = outcome.output {
                let bytes = conduit_audio::REPLY_PLAYBACK_COMPLETION_BYTES as u32;
                if !self.observed || self.draining || output.value.byte_len != bytes {
                    return step_fail(61);
                }
                if !io.output_ready_for(PortId(0), bytes) {
                    return StepOutcome::Await;
                }
                io.send(PortId(0), output.value)
                    .expect("ready reply completion");
            }
            io.consume_host_completion()
                .expect("observed audio playback completion");
            self.pending = None;
            return if self.draining {
                StepOutcome::Complete
            } else {
                StepOutcome::Progress
            };
        }

        if let Some(value) = io.input(PortId(0)) {
            if self.pending.is_some() || self.closed || self.next_request >= self.work.blocks {
                return step_fail(60);
            }
            let Ok(input) = BoundedValueRef::new(value, self.maximum_input) else {
                return step_fail(62);
            };
            let Some(encoded) = input_bytes.input(PortId(0)) else {
                return StepOutcome::Fail(Failure {
                    code: FailureCode::InvalidInput,
                    detail: 185,
                });
            };
            let frame = if self.observed {
                match conduit_audio::PcmReplyEvent::decode(encoded) {
                    Ok(conduit_audio::PcmReplyEvent::Frame { encoded, .. }) => Some(encoded),
                    Ok(conduit_audio::PcmReplyEvent::Completed { .. }) => None,
                    Err(_) => {
                        return StepOutcome::Fail(Failure {
                            code: FailureCode::InvalidInput,
                            detail: 185,
                        })
                    }
                }
            } else {
                Some(encoded)
            };
            if let Some(frame) = frame {
                if let Err(failure) = self.work.frame(frame) {
                    return StepOutcome::Fail(failure);
                }
            }
            let request = RequestId(self.next_request);
            let Some(next) = self.next_request.checked_add(1) else {
                return step_fail(62);
            };
            io.consume(PortId(0)).expect("present audio playback block");
            io.request_host_call(request, HostCallId(0), input)
                .expect("audio playback Host Call");
            self.next_request = next;
            self.pending = Some(request);
            self.draining = false;
            return StepOutcome::Progress;
        }

        if io.input_closed(PortId(0)) && self.pending.is_none() && !self.closed {
            let request = RequestId(self.next_request);
            let Ok(input) = BoundedValueRef::new(self.drain_marker, self.maximum_input) else {
                return step_fail(62);
            };
            io.consume_closed(PortId(0))
                .expect("observed audio playback closure");
            io.request_host_call(request, HostCallId(0), input)
                .expect("audio playback drain Host Call");
            self.next_request = self.next_request.saturating_add(1);
            self.pending = Some(request);
            self.draining = true;
            self.closed = true;
            return StepOutcome::Progress;
        }
        StepOutcome::Await
    }

    fn cancel(&mut self) {
        self.pending = None;
        self.closed = true;
    }
}

const fn step_fail(detail: u16) -> StepOutcome {
    StepOutcome::Fail(Failure {
        code: FailureCode::InvalidLifecycle,
        detail,
    })
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    validate(placement)?;
    let input = maximum_input(placement);
    let completion = if observed(placement) {
        conduit_audio::REPLY_PLAYBACK_COMPLETION_BYTES as u32
    } else {
        0
    };
    Ok(BackBudget {
        // A consumed PCM block remains owned by its Host Call while the Cord
        // admits the next block. The drain marker also stays in backing storage.
        value_items: if observed(placement) { 3 } else { 1 },
        value_bytes: DRAIN_MARKER.len() as u32
            + if observed(placement) {
                input + completion
            } else {
                0
            },
        host_requests: super::audio_stream_budget::AudioStreamBudget::from_placement(placement)?
            .blocks as usize
            + 1,
        sign_items: 64,
        maximum_value_bytes: input,
    })
}

fn prepare(
    placement: &PlannedGear,
    values: &mut HostedValueStore,
) -> Result<InstalledBack, String> {
    validate(placement)?;
    let drain_marker = values
        .store(&DRAIN_MARKER)
        .map_err(|error| format!("store audio/play drain marker: {error:?}"))?;
    Ok(InstalledBack::AudioPlay(AudioPlayBack {
        observed: observed(placement),
        maximum_input: maximum_input(placement),
        work: super::audio_stream_budget::AudioStreamBudget::from_placement(placement)?,
        pending: None,
        next_request: 0,
        drain_marker,
        draining: false,
        closed: false,
    }))
}

fn validate(placement: &PlannedGear) -> Result<(), String> {
    let offer = if observed(placement) {
        conduit_std_offers::audio_observed_reply_play_offer()
    } else {
        offer()
    };
    let operation = &offer.host_calls[0];
    let resource = placement.resources.first();
    let authority = placement.authority.first();
    if placement.kind_id != offer.kind_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.execution_profile_id != offer.implementation.execution_profile_id
        || placement.implementation_id != offer.implementation.implementation_id
        || placement.artifact_id != offer.implementation.artifact_id
        || placement.inputs != offer.inputs
        || placement.outputs != offer.outputs
        || placement.host_calls != offer.host_calls
        || placement.limits != offer.limits
        || placement.inputs.len() != 1
        || placement.inputs[0].port_id.as_str() != "audio"
        || placement.inputs[0].direction != PortDirection::Input
        || placement.resources.len() != 1
        || resource.is_none_or(|binding| {
            binding.class_id.as_str() != conduit_std_offers::AUDIO_PLAYBACK_RESOURCE_CLASS
                || binding.units != 1
                || binding.protected.is_some()
                || binding.compute.is_some()
        })
        || placement.authority.len() != 1
        || authority.is_none_or(|binding| {
            binding.contract_id.as_str() != conduit_std_offers::AUDIO_PLAYBACK_AUTHORITY_CONTRACT
                || binding.host_call_contract_id != operation.contract_id
                || operation.target_kind.as_ref() != Some(&binding.subject_kind)
                || binding.host_id != placement.host_id
                || binding.boot_id != placement.boot_id
                || binding.capability_id != placement.capability_id
        })
        || placement.configuration.len() != 2
    {
        return Err(
            "planned audio/play identity/resource/authority does not match installation"
                .to_string(),
        );
    }
    super::audio_stream_budget::AudioStreamBudget::from_placement(placement)?;
    Ok(())
}

pub(super) fn offer() -> CapabilityOffer {
    conduit_std_offers::audio_play_alsa_hw_offer()
}

pub(super) fn prepare_session(
    placement: &PlannedGear,
    selected: Option<&crate::hosted_audio::HostedPlaybackSelection>,
) -> Result<crate::hosted_audio::PlaybackSession, String> {
    let selected = selected_playback(placement, selected)?.clone();
    if observed(placement) {
        crate::hosted_audio::PlaybackSession::resolved_observed(selected)
    } else {
        crate::hosted_audio::PlaybackSession::resolved(selected)
    }
}

pub(super) fn selected_playback<'a>(
    placement: &PlannedGear,
    selected: Option<&'a crate::hosted_audio::HostedPlaybackSelection>,
) -> Result<&'a crate::hosted_audio::HostedPlaybackSelection, String> {
    validate(placement)?;
    let selected = selected.ok_or_else(|| {
        "planned audio/play has no exact selected hosted playback resource".to_string()
    })?;
    let realization = if observed(placement) {
        selected
            .observed_reply_realization(placement.host_id.clone())
            .ok_or("observed reply playback needs the checked direct speaker")?
    } else {
        selected.realization_advertisement(placement.host_id.clone())
    };
    if selected.boot_id != placement.boot_id
        || selected.offer_generation != placement.offer_generation
        || placement.resources[0].pool_id != selected.pool_id()
        || placement.realization_characteristics != realization.characteristics
    {
        return Err("planned audio/play resource is stale or differs from selection".to_string());
    }
    Ok(selected)
}

pub(super) fn execute_request(
    scheduler: &mut super::InstalledScheduler,
    session: &mut crate::hosted_audio::PlaybackSession,
    input: ValueRef,
    contract: &str,
) -> Result<conduit_kernel::HostCallOutcome, String> {
    let bytes = scheduler
        .host_value(input)
        .map_err(|error| format!("read playback input: {error:?}"))?;
    if contract != conduit_std_offers::AUDIO_OBSERVED_REPLY_PLAY_OPERATION || bytes == DRAIN_MARKER
    {
        return Ok(execute(session, bytes));
    }
    let result = session.reply_event(bytes);
    let completion = match result {
        Ok(completion) => completion,
        Err(error) => return Ok(failure_outcome(error)),
    };
    let output = completion
        .map(|completion| {
            let value = scheduler
                .store_host_value(&completion.encode())
                .map_err(|error| format!("store reply playback completion: {error:?}"))?;
            BoundedValueRef::new(value, conduit_audio::REPLY_PLAYBACK_COMPLETION_BYTES as u32)
                .map_err(|error| format!("bound reply playback completion: {error:?}"))
        })
        .transpose()?;
    Ok(conduit_kernel::HostCallOutcome {
        disposition: HostCallDisposition::Completed,
        output,
        failure: None,
    })
}

pub(super) fn execute(
    session: &mut crate::hosted_audio::PlaybackSession,
    input: &[u8],
) -> conduit_kernel::HostCallOutcome {
    let result = if input == DRAIN_MARKER {
        session.drain()
    } else {
        session.write_frame(input)
    };
    match result {
        Ok(()) => conduit_kernel::HostCallOutcome {
            disposition: HostCallDisposition::Completed,
            output: None,
            failure: None,
        },
        Err(error) => failure_outcome(error),
    }
}

pub(super) fn failure_outcome(
    error: crate::hosted_audio::PlaybackFailure,
) -> conduit_kernel::HostCallOutcome {
    use crate::hosted_audio::PlaybackFailure;
    let (disposition, code, detail) = match error {
        PlaybackFailure::StaleObservation => (
            conduit_kernel::HostCallDisposition::Denied,
            conduit_kernel::FailureCode::HostCallDenied,
            70,
        ),
        PlaybackFailure::DeviceBusy => (
            conduit_kernel::HostCallDisposition::Denied,
            conduit_kernel::FailureCode::HostCallDenied,
            71,
        ),
        PlaybackFailure::OpenFailed => (
            conduit_kernel::HostCallDisposition::Failed,
            conduit_kernel::FailureCode::HostCallFailed,
            72,
        ),
        PlaybackFailure::InvalidPcm | PlaybackFailure::DiscontinuousInput => (
            conduit_kernel::HostCallDisposition::Failed,
            conduit_kernel::FailureCode::InvalidInput,
            73,
        ),
        PlaybackFailure::StagingExceeded => (
            conduit_kernel::HostCallDisposition::Failed,
            conduit_kernel::FailureCode::WorkBudgetExhausted,
            80,
        ),
        PlaybackFailure::Underrun => (
            conduit_kernel::HostCallDisposition::Failed,
            conduit_kernel::FailureCode::HostCallFailed,
            74,
        ),
        PlaybackFailure::ProviderLost => (
            conduit_kernel::HostCallDisposition::Failed,
            conduit_kernel::FailureCode::HostCallFailed,
            75,
        ),
        PlaybackFailure::WriteFailed => (
            conduit_kernel::HostCallDisposition::Failed,
            conduit_kernel::FailureCode::HostCallFailed,
            76,
        ),
        PlaybackFailure::DrainFailed => (
            conduit_kernel::HostCallDisposition::Failed,
            conduit_kernel::FailureCode::HostCallFailed,
            77,
        ),
        PlaybackFailure::CloseFailed => (
            conduit_kernel::HostCallDisposition::Failed,
            conduit_kernel::FailureCode::HostCallFailed,
            78,
        ),
        PlaybackFailure::InvalidLifecycle => (
            conduit_kernel::HostCallDisposition::Failed,
            conduit_kernel::FailureCode::InvalidLifecycle,
            79,
        ),
    };
    conduit_kernel::HostCallOutcome {
        disposition,
        output: None,
        failure: Some(conduit_kernel::Failure { code, detail }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_kernel::{
        scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
        HostCallOutcome,
    };

    #[test]
    fn input_is_serialized_and_close_requests_exact_drain() {
        let mut operation = AudioPlayBack {
            observed: false,
            maximum_input: conduit_semantic_catalog::AUDIO_PLAY_ALSA_PCM_BLOCK_BYTES,
            work: super::super::audio_stream_budget::AudioStreamBudget::playback_for_test(),
            pending: None,
            next_request: 0,
            drain_marker: ValueRef {
                slot: 9,
                generation: 1,
                byte_len: 1,
            },
            draining: false,
            closed: false,
        };
        let header = conduit_audio::PcmFrameHeader::new(
            conduit_audio::PcmSampleRepresentation::Signed16LittleEndian,
            48000,
            conduit_audio::PcmChannelLayout::StereoLeftRight,
            1,
            1,
            0,
            false,
        )
        .unwrap();
        let mut encoded = header.encode().to_vec();
        encoded.extend_from_slice(&[0; 4]);
        let value = ValueRef {
            slot: 2,
            generation: 1,
            byte_len: encoded.len() as u32,
        };
        let mut io = StepIo::test_frame([Some(value)], [false], [None], None, 8);
        assert_eq!(
            operation.step(&mut io, &StepInputBytes::test_frame([Some(&encoded)], None)),
            StepOutcome::Progress
        );
        assert_eq!(
            io.test_host_request()
                .map(|request| (request.0, request.2.value)),
            Some((RequestId(0), value))
        );
        assert!(io.test_consumed(PortId(0)));
        let mut io = StepIo::test_frame(
            [None],
            [false],
            [None],
            Some((
                RequestId(0),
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
            StepOutcome::Progress
        );
        assert!(io.test_host_completion_consumed());
        let mut io = StepIo::test_frame([None], [true], [None], None, 8);
        assert_eq!(
            operation.step(&mut io, &StepInputBytes::test_frame([None], None)),
            StepOutcome::Progress
        );
        assert_eq!(
            io.test_host_request()
                .map(|request| (request.0, request.2.value)),
            Some((RequestId(1), operation.drain_marker))
        );
        assert!(io.test_consumed_closed(PortId(0)));
    }
}
