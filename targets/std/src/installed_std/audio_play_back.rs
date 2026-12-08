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

pub(super) static CONTINUOUS_AUDIO_PLAY_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::AUDIO_CONTINUOUS_PLAY_ALSA_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) static REPLY_AUDIO_PLAY_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::AUDIO_PLAY_PCM_REPLY_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) fn supports_call(contract: &str) -> bool {
    matches!(
        contract,
        HOST_CALL | conduit_std_offers::AUDIO_PLAY_PCM_REPLY_OPERATION
    )
}

fn reply(placement: &PlannedGear) -> bool {
    placement.implementation_id.as_str() == conduit_std_offers::AUDIO_PLAY_PCM_REPLY_IMPLEMENTATION
}

pub(super) fn supports(placement: &PlannedGear) -> bool {
    matches!(
        placement.implementation_id.as_str(),
        conduit_std_offers::AUDIO_PLAY_ALSA_HW_IMPLEMENTATION
            | conduit_std_offers::AUDIO_CONTINUOUS_PLAY_ALSA_IMPLEMENTATION
            | conduit_std_offers::AUDIO_PLAY_PCM_REPLY_IMPLEMENTATION
    )
}

fn continuous(placement: &PlannedGear) -> bool {
    reply(placement)
        || placement.implementation_id.as_str()
            == conduit_std_offers::AUDIO_CONTINUOUS_PLAY_ALSA_IMPLEMENTATION
}

pub(super) struct AudioPlayBack {
    work: Option<super::audio_stream_budget::AudioStreamBudget>,
    pending: Option<RequestId>,
    next_request: u32,
    drain_marker: ValueRef,
    maximum_input_bytes: u32,
    reply: bool,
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
            if outcome.disposition != HostCallDisposition::Completed || outcome.output.is_some() {
                return step_fail(61);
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
            if self.pending.is_some()
                || self.closed
                || self
                    .work
                    .is_some_and(|work| self.next_request >= work.blocks)
            {
                return step_fail(60);
            }
            let Ok(input) = BoundedValueRef::new(value, self.maximum_input_bytes) else {
                return step_fail(62);
            };
            let Some(encoded) = input_bytes.input(PortId(0)) else {
                return StepOutcome::Fail(Failure {
                    code: FailureCode::InvalidInput,
                    detail: 185,
                });
            };
            let request = RequestId(self.next_request);
            let Some(next) = self.next_request.checked_add(1) else {
                return StepOutcome::Fail(Failure {
                    code: FailureCode::WorkBudgetExhausted,
                    detail: 62,
                });
            };
            if let Some(work) = &mut self.work {
                if let Err(failure) = work.frame(encoded) {
                    return StepOutcome::Fail(failure);
                }
            } else if let Err(failure) = if self.reply {
                Ok(())
            } else {
                validate_standing_frame(encoded)
            } {
                return StepOutcome::Fail(failure);
            }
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
            let Ok(input) = BoundedValueRef::new(self.drain_marker, self.maximum_input_bytes)
            else {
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

fn validate_standing_frame(input: &[u8]) -> Result<(), Failure> {
    use conduit_audio::{PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation};

    let invalid = Failure {
        code: FailureCode::InvalidInput,
        detail: 185,
    };
    let (header, _) = PcmFrameHeader::decode_frame(input).map_err(|_| invalid)?;
    if header.sample_rate_hz != 48_000
        || header.representation != PcmSampleRepresentation::Signed16LittleEndian
        || header.layout != PcmChannelLayout::StereoLeftRight
        || header.frame_count > conduit_semantic_catalog::AUDIO_PLAY_ALSA_PERIOD_FRAMES
    {
        return Err(invalid);
    }
    Ok(())
}

const fn step_fail(detail: u16) -> StepOutcome {
    StepOutcome::Fail(Failure {
        code: FailureCode::InvalidLifecycle,
        detail,
    })
}

impl AudioPlayBack {}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    validate(placement)?;
    Ok(BackBudget {
        value_items: 1,
        value_bytes: DRAIN_MARKER.len() as u32,
        host_requests: if continuous(placement) {
            1
        } else {
            super::audio_stream_budget::AudioStreamBudget::from_placement(placement)?.blocks
                as usize
                + 1
        },
        sign_items: 64,
        maximum_value_bytes: placement.host_calls[0].maximum_input_bytes,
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
        work: if continuous(placement) {
            None
        } else {
            Some(super::audio_stream_budget::AudioStreamBudget::from_placement(placement)?)
        },
        pending: None,
        next_request: 0,
        drain_marker,
        maximum_input_bytes: placement.host_calls[0].maximum_input_bytes,
        reply: reply(placement),
        draining: false,
        closed: false,
    }))
}

fn validate(placement: &PlannedGear) -> Result<(), String> {
    let offer = if reply(placement) {
        conduit_std_offers::audio_play_pcm_reply_alsa_offer()
    } else if continuous(placement) {
        conduit_std_offers::audio_continuous_play_alsa_offer()
    } else {
        offer()
    };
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
                || binding.host_call_contract_id != offer.host_calls[0].contract_id
                || binding.subject_kind.as_str() != conduit_audio::AUDIO_PCM_INFO_ID
                || binding.host_id != placement.host_id
                || binding.boot_id != placement.boot_id
                || binding.capability_id != placement.capability_id
        })
        || placement.configuration.len() != if continuous(placement) { 0 } else { 2 }
    {
        return Err(
            "planned audio/play identity/resource/authority does not match installation"
                .to_string(),
        );
    }
    if !continuous(placement) {
        super::audio_stream_budget::AudioStreamBudget::from_placement(placement)?;
    }
    Ok(())
}

pub(super) fn offer() -> CapabilityOffer {
    conduit_std_offers::audio_play_alsa_hw_offer()
}

pub(super) fn prepare_session(
    placement: &PlannedGear,
    selected: Option<&crate::hosted_audio::HostedPlaybackSelection>,
) -> Result<crate::hosted_audio::PlaybackSession, String> {
    validate(placement)?;
    let selected = selected.ok_or_else(|| {
        "planned audio/play has no exact selected hosted playback resource".to_string()
    })?;
    let realization = if continuous(placement) {
        selected
            .continuous_realization_advertisement(placement.host_id.clone())
            .ok_or("continuous playback requires the direct selected speaker route")?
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
    crate::hosted_audio::PlaybackSession::resolved(selected.clone())
}

pub(super) fn execute(
    session: &mut crate::hosted_audio::PlaybackSession,
    contract: &str,
    input: &[u8],
) -> conduit_kernel::HostCallOutcome {
    let result = if contract == conduit_std_offers::AUDIO_PLAY_PCM_REPLY_OPERATION {
        match session {
            crate::hosted_audio::PlaybackSession::Alsa(session) if input == DRAIN_MARKER => {
                session.finish_reply_playback()
            }
            crate::hosted_audio::PlaybackSession::Alsa(session) => session.play_reply_event(input),
            _ => Err(crate::hosted_audio::PlaybackFailure::InvalidLifecycle),
        }
    } else if input == DRAIN_MARKER {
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

fn failure_outcome(error: crate::hosted_audio::PlaybackFailure) -> conduit_kernel::HostCallOutcome {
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
        PlaybackFailure::WriteTimedOut => (
            conduit_kernel::HostCallDisposition::Failed,
            conduit_kernel::FailureCode::HostCallFailed,
            81,
        ),
        PlaybackFailure::DrainFailed => (
            conduit_kernel::HostCallDisposition::Failed,
            conduit_kernel::FailureCode::HostCallFailed,
            77,
        ),
        PlaybackFailure::DrainTimedOut => (
            conduit_kernel::HostCallDisposition::Failed,
            conduit_kernel::FailureCode::HostCallFailed,
            82,
        ),
        PlaybackFailure::CloseFailed => (
            conduit_kernel::HostCallDisposition::Failed,
            conduit_kernel::FailureCode::HostCallFailed,
            78,
        ),
        PlaybackFailure::CloseTimedOut => (
            conduit_kernel::HostCallDisposition::Failed,
            conduit_kernel::FailureCode::HostCallFailed,
            83,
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
            work: Some(super::super::audio_stream_budget::AudioStreamBudget::playback_for_test()),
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

    #[test]
    fn continuous_playback_steps_past_finite_limits_and_drains() {
        let mut back = AudioPlayBack {
            work: None,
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
        let complete = HostCallOutcome {
            disposition: HostCallDisposition::Completed,
            output: None,
            failure: None,
        };
        for sequence in 0..40_000 {
            let pcm = [0; 240 * 4];
            let header = conduit_audio::PcmFrameHeader::new(
                conduit_audio::PcmSampleRepresentation::Signed16LittleEndian,
                48_000,
                conduit_audio::PcmChannelLayout::StereoLeftRight,
                240,
                1,
                u64::from(sequence) * 240,
                false,
            )
            .unwrap();
            let encoded = header.encode_frame(&pcm).unwrap();
            let value = ValueRef {
                slot: 2,
                generation: sequence + 1,
                byte_len: encoded.len() as u32,
            };
            let mut input = StepIo::test_frame([Some(value)], [false], [None], None, 8);
            assert_eq!(
                back.step(
                    &mut input,
                    &StepInputBytes::test_frame([Some(&encoded)], None)
                ),
                StepOutcome::Progress
            );
            assert_eq!(
                input.test_host_request().map(|request| request.0),
                Some(RequestId(u32::from(sequence)))
            );
            let mut completion = StepIo::test_frame(
                [None],
                [false],
                [None],
                Some((RequestId(u32::from(sequence)), complete)),
                8,
            );
            assert_eq!(
                back.step(&mut completion, &StepInputBytes::test_frame([None], None)),
                StepOutcome::Progress
            );
        }
        let mut closed = StepIo::test_frame([None], [true], [None], None, 8);
        assert_eq!(
            back.step(&mut closed, &StepInputBytes::test_frame([None], None)),
            StepOutcome::Progress
        );
        assert_eq!(
            closed.test_host_request().map(|request| request.0),
            Some(RequestId(40_000))
        );
        let mut drained = StepIo::test_frame(
            [None],
            [false],
            [None],
            Some((RequestId(40_000), complete)),
            8,
        );
        assert_eq!(
            back.step(&mut drained, &StepInputBytes::test_frame([None], None)),
            StepOutcome::Complete
        );
    }
}
