//! A member retains the exact Host Call while its selected clip recognizer works.
use super::*;
use crate::hosted_speech_recognition::{
    PendingRecognition, RecognitionProgress, WhisperFailure, WhisperSpeechAdapter,
};
use conduit_kernel::scheduler::HostCallCancellation;

pub(super) struct PendingClip {
    request: HostCallRequest,
    maximum_output_bytes: u32,
    recognition: PendingRecognition,
}

impl InstalledRemoteFragment {
    pub(crate) fn begin_member_whisper_clip(
        &mut self,
        request: HostCallRequest,
        adapter: Option<&mut WhisperSpeechAdapter>,
        stopped: impl Fn() -> bool,
    ) -> Result<bool, String> {
        let work = self.host_request_view(request)?;
        if work.contract_id.as_str() != conduit_std_offers::WHISPER_CLIP_SPEECH_OPERATION {
            return Ok(false);
        }
        let maximum_output_bytes = work.maximum_output_bytes;
        let language = self.whisper_languages.get(request.node)?;
        let result = match adapter {
            Some(adapter) if self.pending_whisper_clip.is_none() => {
                language.begin_clip(adapter, work.input, stopped)
            }
            Some(_) => Err(WhisperFailure::InvalidProvider),
            None => Err(WhisperFailure::MissingProvider),
        };
        self.advance_whisper_clip(request, maximum_output_bytes, result)?;
        Ok(true)
    }

    pub(crate) fn poll_member_whisper_clip(
        &mut self,
        adapter: Option<&mut WhisperSpeechAdapter>,
        stopped: impl Fn() -> bool,
    ) -> Result<bool, String> {
        let Some(pending) = self.pending_whisper_clip.take() else {
            return Ok(false);
        };
        let result = match adapter {
            Some(adapter) => pending.recognition.poll(adapter, stopped()),
            None => Err(WhisperFailure::ProviderLost),
        };
        let finished = !matches!(result, Ok(RecognitionProgress::Pending(_)));
        self.advance_whisper_clip(pending.request, pending.maximum_output_bytes, result)?;
        Ok(finished)
    }

    pub(crate) fn cancel_pending_whisper_clip(
        &mut self,
        cancellation: HostCallCancellation,
    ) -> Result<bool, String> {
        let Some(pending) = self.pending_whisper_clip.as_ref() else {
            return Ok(false);
        };
        let request = pending.request;
        if request.node != cancellation.node
            || request.call != cancellation.call
            || request.request != cancellation.request
        {
            return Ok(false);
        }
        self.pending_whisper_clip = None;
        self.advance_whisper_clip(request, 0, Err(WhisperFailure::Cancelled))?;
        Ok(true)
    }

    fn advance_whisper_clip(
        &mut self,
        request: HostCallRequest,
        maximum_output_bytes: u32,
        result: Result<RecognitionProgress, WhisperFailure>,
    ) -> Result<(), String> {
        let outcome = match result {
            Ok(RecognitionProgress::Pending(recognition)) => {
                self.pending_whisper_clip = Some(PendingClip {
                    request,
                    maximum_output_bytes,
                    recognition,
                });
                return Ok(());
            }
            Ok(RecognitionProgress::Completed(encoded))
                if encoded.len() <= maximum_output_bytes as usize =>
            {
                let value = self
                    .scheduler
                    .store_host_value(&encoded)
                    .map_err(|error| format!("store remote Whisper recognition: {error:?}"))?;
                HostCallOutcome {
                    disposition: HostCallDisposition::Completed,
                    output: Some(
                        BoundedValueRef::new(value, maximum_output_bytes).map_err(|error| {
                            format!("bound remote Whisper recognition: {error:?}")
                        })?,
                    ),
                    failure: None,
                }
            }
            Ok(RecognitionProgress::Completed(_)) => {
                super::super::whisper_speech_back::failure_outcome(WhisperFailure::OutputOverflow)
            }
            Err(error) => super::super::whisper_speech_back::failure_outcome(error),
        };
        self.complete_host_call(request, outcome)
    }
}
