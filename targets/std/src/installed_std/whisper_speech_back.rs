//! Installed operation for initialized hosted Whisper speech recognition.

use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::PlannedGear;
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    BoundedValueRef, Failure, FailureCode, HostCallDisposition, HostCallId, HostCallOutcome,
    PortId, RequestId,
};

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::WHISPER_SPEECH_IMPLEMENTATION,
    budget,
    prepare,
};
pub(super) static CLIP_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::WHISPER_CLIP_SPEECH_IMPLEMENTATION,
    budget: clip_budget,
    prepare: prepare_clip,
};

pub(super) static WINDOWS_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::WHISPER_WINDOWS_IMPLEMENTATION,
    budget: windows_budget,
    prepare: prepare_windows,
};

pub(super) static COMMITTED_CLIPS_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::WHISPER_COMMITTED_CLIPS_IMPLEMENTATION,
    budget: committed_clips_budget,
    prepare: prepare_committed_clips,
};

pub(super) struct WhisperSpeechBack {
    pending: Option<RequestId>,
    next_request: u16,
    maximum_requests: u16,
    closing_flow: bool,
    emitted: bool,
    maximum_input_bytes: u32,
}

impl<const PORTS: usize> StepBack<PORTS> for WhisperSpeechBack {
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
                        .expect("observed Whisper completion");
                    io.send(PortId(0), output.value)
                        .expect("ready Whisper output");
                    self.pending = None;
                    self.emitted = !self.closing_flow;
                    StepOutcome::Progress
                }
                (HostCallDisposition::Completed, None, None) if self.closing_flow => {
                    io.consume_host_completion()
                        .expect("observed silent recognition window");
                    self.pending = None;
                    StepOutcome::Progress
                }
                (HostCallDisposition::Denied, _, _) => step_fail(FailureCode::HostCallDenied, 2),
                (HostCallDisposition::Cancelled, _, _) => step_fail(FailureCode::Cancelled, 3),
                (_, _, Some(failure)) => StepOutcome::Fail(failure),
                _ => step_fail(FailureCode::HostCallFailed, 4),
            }
        } else if let Some(value) = io.input(PortId(0)) {
            if self.pending.is_some() {
                return if self.closing_flow {
                    StepOutcome::Await
                } else {
                    step_fail(FailureCode::InvalidLifecycle, 5)
                };
            }
            let Ok(input) = BoundedValueRef::new(value, self.maximum_input_bytes) else {
                return step_fail(FailureCode::InvalidInput, 1);
            };
            if self.next_request == self.maximum_requests {
                return step_fail(FailureCode::WorkBudgetExhausted, 1);
            }
            let request = RequestId(u32::from(self.next_request));
            io.consume(PortId(0)).expect("present Whisper input");
            io.request_host_call(request, HostCallId(0), input)
                .expect("Whisper Host Call");
            self.next_request += 1;
            self.pending = Some(request);
            StepOutcome::Progress
        } else if self.closing_flow && self.pending.is_none() && io.input_closed(PortId(0)) {
            io.consume_closed(PortId(0))
                .expect("observed window Flow close");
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

impl WhisperSpeechBack {}

pub(super) fn execute(
    adapter: Option<&mut crate::hosted_speech_recognition::WhisperSpeechAdapter>,
    input: &[u8],
    language: &conduit_language::LanguageRequest,
    cancelled: impl FnMut() -> bool,
) -> Result<Vec<u8>, crate::hosted_speech_recognition::WhisperFailure> {
    adapter
        .ok_or(crate::hosted_speech_recognition::WhisperFailure::MissingProvider)?
        .recognize(input, language, cancelled)
}

pub(super) fn execute_clip(
    adapter: Option<&mut crate::hosted_speech_recognition::WhisperSpeechAdapter>,
    input: &[u8],
    language: &conduit_language::LanguageRequest,
    cancelled: impl FnMut() -> bool,
) -> Result<Vec<u8>, crate::hosted_speech_recognition::WhisperFailure> {
    adapter
        .ok_or(crate::hosted_speech_recognition::WhisperFailure::MissingProvider)?
        .recognize_clip(input, language, cancelled)
}

pub(super) fn failure_outcome(
    failure: crate::hosted_speech_recognition::WhisperFailure,
) -> HostCallOutcome {
    use crate::hosted_speech_recognition::WhisperFailure as Whisper;
    let (disposition, code, detail) = match failure {
        Whisper::MissingProvider => (HostCallDisposition::Denied, FailureCode::HostCallDenied, 1),
        Whisper::Language(refusal) => (
            HostCallDisposition::Denied,
            FailureCode::HostCallDenied,
            refusal.host_detail(),
        ),
        Whisper::InvalidPcm
        | Whisper::InvalidClip
        | Whisper::UnsupportedPcmProfile
        | Whisper::AudioOverflow => (HostCallDisposition::Failed, FailureCode::InvalidInput, 2),
        Whisper::Cancelled => (HostCallDisposition::Cancelled, FailureCode::Cancelled, 3),
        Whisper::ProviderChanged => (HostCallDisposition::Failed, FailureCode::HostCallFailed, 8),
        Whisper::Timeout => (HostCallDisposition::Failed, FailureCode::HostCallFailed, 4),
        Whisper::OutputOverflow => (
            HostCallDisposition::Failed,
            FailureCode::WorkBudgetExhausted,
            5,
        ),
        Whisper::ProviderLost => (HostCallDisposition::Failed, FailureCode::HostCallFailed, 6),
        Whisper::SpawnFailed => (HostCallDisposition::Failed, FailureCode::HostCallFailed, 9),
        Whisper::ReadFailed => (HostCallDisposition::Failed, FailureCode::HostCallFailed, 10),
        Whisper::InvalidProvider => (HostCallDisposition::Failed, FailureCode::HostCallFailed, 11),
        Whisper::InvalidLimits => (HostCallDisposition::Failed, FailureCode::HostCallFailed, 12),
    };
    HostCallOutcome {
        disposition,
        output: None,
        failure: Some(Failure { code, detail }),
    }
}

fn validate(placement: &PlannedGear) -> Result<(), String> {
    let offer = conduit_std_offers::whisper_speech_offer();
    validate_finite_offer(placement, &offer)
}

fn validate_finite_offer(
    placement: &PlannedGear,
    offer: &conduit_core::CapabilityOffer,
) -> Result<(), String> {
    validate_offer(placement, offer)?;
    crate::hosted_language::admit(placement)
        .map_err(|error| format!("Whisper Language preparation: {error:?}"))?;
    Ok(())
}

fn validate_offer(
    placement: &PlannedGear,
    offer: &conduit_core::CapabilityOffer,
) -> Result<(), String> {
    if placement.kind_id != offer.kind_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.execution_profile_id != offer.implementation.execution_profile_id
        || placement.implementation_id != offer.implementation.implementation_id
        || placement.artifact_id != offer.implementation.artifact_id
        || placement.inputs != offer.inputs
        || placement.outputs != offer.outputs
        || placement.host_calls != offer.host_calls
        || placement.configuration.len() != 1
        || placement.resources.len() != 1
        || placement.resources[0].class_id.as_str()
            != conduit_std_offers::WHISPER_PROCESS_RESOURCE_CLASS
        || placement.resources[0].units != 1
    {
        return Err("planned Whisper speech recognition does not match its installation".into());
    }
    Ok(())
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    validate(placement)?;
    Ok(BackBudget {
        value_items: 1,
        value_bytes: conduit_tongues::MAXIMUM_RECOGNITION_RESULT_BYTES as u32,
        host_requests: 1,
        sign_items: 16,
        maximum_value_bytes: conduit_tongues::MAXIMUM_RECOGNITION_AUDIO_BYTES as u32,
    })
}

fn clip_budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    validate_finite_offer(placement, &conduit_std_offers::whisper_clip_speech_offer())?;
    Ok(BackBudget {
        value_items: 1,
        value_bytes: conduit_tongues::MAXIMUM_RECOGNITION_RESULT_BYTES as u32,
        host_requests: 1,
        sign_items: 16,
        maximum_value_bytes: conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32,
    })
}

fn prepare(
    placement: &PlannedGear,
    _values: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    validate(placement)?;
    Ok(InstalledBack::WhisperSpeech(WhisperSpeechBack {
        pending: None,
        next_request: 0,
        maximum_requests: 1,
        closing_flow: false,
        emitted: false,
        maximum_input_bytes: conduit_tongues::MAXIMUM_RECOGNITION_AUDIO_BYTES as u32,
    }))
}

fn prepare_clip(
    placement: &PlannedGear,
    _values: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    validate_finite_offer(placement, &conduit_std_offers::whisper_clip_speech_offer())?;
    Ok(InstalledBack::WhisperSpeech(WhisperSpeechBack {
        pending: None,
        next_request: 0,
        maximum_requests: 1,
        closing_flow: false,
        emitted: false,
        maximum_input_bytes: conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32,
    }))
}

fn windows_budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    window_budget(placement, conduit_std_offers::whisper_windows_offer_ref())
}

fn committed_clips_budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    window_budget(
        placement,
        conduit_std_offers::whisper_committed_clips_offer_ref(),
    )
}

fn window_budget(
    placement: &PlannedGear,
    offer: &conduit_core::CapabilityOffer,
) -> Result<BackBudget, String> {
    validate_offer(placement, offer)?;
    let maximum = conduit_tongues::MAXIMUM_RECOGNITION_WINDOWS;
    Ok(BackBudget {
        value_items: 1,
        value_bytes: offer.host_calls[0].maximum_output_bytes,
        host_requests: usize::from(maximum),
        sign_items: maximum * 8,
        maximum_value_bytes: conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32,
    })
}

fn prepare_windows(
    placement: &PlannedGear,
    _values: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    prepare_window(placement, conduit_std_offers::whisper_windows_offer_ref())
}

fn prepare_committed_clips(
    placement: &PlannedGear,
    _values: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    prepare_window(
        placement,
        conduit_std_offers::whisper_committed_clips_offer_ref(),
    )
}

fn prepare_window(
    placement: &PlannedGear,
    offer: &conduit_core::CapabilityOffer,
) -> Result<InstalledBack, String> {
    validate_offer(placement, offer)?;
    Ok(InstalledBack::WhisperSpeech(WhisperSpeechBack {
        pending: None,
        next_request: 0,
        maximum_requests: conduit_tongues::MAXIMUM_RECOGNITION_WINDOWS,
        closing_flow: true,
        emitted: false,
        maximum_input_bytes: conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hosted_speech_recognition::WhisperFailure;

    #[test]
    fn worker_failures_keep_distinct_details_without_emitting_values() {
        for (failure, detail) in [
            (WhisperFailure::ProviderLost, 6),
            (WhisperFailure::ProviderChanged, 8),
            (WhisperFailure::SpawnFailed, 9),
            (WhisperFailure::ReadFailed, 10),
            (WhisperFailure::InvalidProvider, 11),
            (WhisperFailure::InvalidLimits, 12),
        ] {
            let outcome = failure_outcome(failure);
            assert_eq!(outcome.disposition, HostCallDisposition::Failed);
            assert!(outcome.output.is_none());
            assert_eq!(
                outcome.failure,
                Some(Failure {
                    code: FailureCode::HostCallFailed,
                    detail,
                }),
            );
        }
    }
}
