//! One dispatched Whisper window owned by its installed remote fragment.
use super::super::whisper_speech_back;
use super::*;
use crate::hosted_speech_recognition::{
    window_worker::WhisperWindowWorker, PendingRecognition, WhisperFailure, WhisperSpeechAdapter,
};
use conduit_kernel::scheduler::HostCallCancellation;

pub(super) struct PendingWhisperWindow {
    request: HostCallRequest,
    operation: Option<PendingRecognition>,
}

impl InstalledRemoteFragment {
    pub(crate) fn prepare_whisper_window_worker(
        &mut self,
        fragment: &PlanFragment,
        adapter: Option<&WhisperSpeechAdapter>,
        ledger: Option<&crate::kernel_preparation::KernelResourceLedger>,
    ) -> Result<(), String> {
        let mut selected = fragment.placements.iter().filter(|gear| {
            gear.implementation_id.as_str() == conduit_std_offers::WHISPER_WINDOWS_IMPLEMENTATION
        });
        let Some(gear) = selected.next() else {
            return Ok(());
        };
        if selected.next().is_some() {
            return Err("one installed fragment admits one Whisper window worker".into());
        }
        let adapter = adapter.ok_or("Whisper window needs the selected adapter")?;
        let node = self
            .lowered
            .identity
            .node_for_placement(&gear.placement_id)
            .ok_or("Whisper window has no exact lowered node")?;
        let language = self.whisper_languages.get(node)?.for_windows(adapter)?;
        let capacity = conduit_audio::MAXIMUM_PCM_CLIP_BYTES;
        let worker = match ledger {
            #[cfg(target_os = "linux")]
            Some(ledger) => {
                WhisperWindowWorker::prepare_on_image(adapter, language, capacity, ledger)?
            }
            #[cfg(not(target_os = "linux"))]
            Some(_) => return Err("selected IMAGE requires a Linux Whisper launch worker".into()),
            None => WhisperWindowWorker::prepare(adapter, language, capacity)?,
        };
        self.whisper_window_worker = Some(worker);
        self.whisper_window_output = vec![0; conduit_tongues::MAXIMUM_RECOGNITION_EVENT_BYTES];
        Ok(())
    }

    pub(crate) fn retire_whisper_window_worker(&mut self) {
        self.pending_whisper_window.take();
        self.whisper_window_worker.take();
    }

    pub(crate) fn begin_whisper_window(
        &mut self,
        request: HostCallRequest,
        adapter: Option<&mut WhisperSpeechAdapter>,
    ) -> Result<bool, String> {
        let work = self.host_request_view(request)?;
        if work.contract_id.as_str() != conduit_std_offers::WHISPER_WINDOWS_OPERATION {
            return Ok(false);
        }
        if self.pending_whisper_window.is_some()
            || !self.scheduler.host_call_is_pending(request)
            || request.input.admitted_bytes != conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32
            || work.maximum_output_bytes != conduit_tongues::MAXIMUM_RECOGNITION_EVENT_BYTES as u32
        {
            return Err("Whisper window differs from the fragment's admitted request".into());
        }
        let input = self
            .scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("read Whisper window input: {error:?}"))?;
        if adapter.is_some() && self.whisper_window_worker.is_some() && is_silent_window(input) {
            self.finish_whisper_window(request, Ok(0))?;
            return Ok(true);
        }
        let result = adapter
            .ok_or(WhisperFailure::MissingProvider)
            .and_then(|adapter| {
                adapter.begin_operation()?;
                self.whisper_window_worker
                    .as_mut()
                    .ok_or(WhisperFailure::MissingProvider)?
                    .dispatch(input)
            });
        match result {
            Ok(()) => {
                self.pending_whisper_window = Some(PendingWhisperWindow {
                    request,
                    operation: None,
                })
            }
            Err(error) => self.finish_whisper_window(request, Err(error))?,
        }
        Ok(true)
    }

    pub(crate) fn poll_whisper_window(
        &mut self,
        adapter: Option<&mut WhisperSpeechAdapter>,
    ) -> Result<bool, String> {
        let Some(pending) = self.pending_whisper_window.as_mut() else {
            return Ok(false);
        };
        let request = pending.request;
        if pending.operation.is_none() {
            let result = self
                .whisper_window_worker
                .as_mut()
                .ok_or("pending Whisper window lost its launch worker")?
                .poll();
            match result {
                Ok(None) => return Ok(false),
                Ok(Some(operation)) => pending.operation = Some(operation),
                Err(error) => {
                    self.pending_whisper_window.take();
                    self.finish_whisper_window(request, Err(error))?;
                    return Ok(true);
                }
            }
        }
        let output = &mut self.whisper_window_output;
        let event = match adapter {
            Some(adapter) => adapter.poll_recognition_with(
                pending.operation.as_mut().expect("Whisper launch finished"),
                false,
                |transcript| {
                    conduit_tongues::write_window_event(transcript.into_result()?, output)
                        .map(|length| length.unwrap_or(0))
                        .map_err(|_| WhisperFailure::OutputOverflow)
                },
            ),
            None => Err(WhisperFailure::MissingProvider),
        };
        let event = match event {
            Ok(None) => return Ok(false),
            Ok(Some(event)) => Ok(event),
            Err(error) => Err(error),
        };
        self.pending_whisper_window.take();
        self.finish_whisper_window(request, event)?;
        Ok(true)
    }

    pub(crate) fn cancel_whisper_window(
        &mut self,
        cancellation: HostCallCancellation,
    ) -> Result<bool, String> {
        let operation = self
            .lowered
            .host_calls
            .iter()
            .find(|operation| {
                operation.node == cancellation.node && operation.call == cancellation.call
            })
            .ok_or("Whisper cancellation has no exact selector")?;
        if operation.contract_id.as_str() != conduit_std_offers::WHISPER_WINDOWS_OPERATION {
            return Ok(false);
        }
        let pending = self
            .pending_whisper_window
            .as_ref()
            .filter(|pending| {
                pending.request.node == cancellation.node
                    && pending.request.call == cancellation.call
                    && pending.request.request == cancellation.request
            })
            .ok_or("Whisper cancellation differs from its original request")?;
        let request = pending.request;
        self.pending_whisper_window.take();
        self.whisper_window_worker.take();
        self.finish_whisper_window(request, Err(WhisperFailure::Cancelled))?;
        Ok(true)
    }

    fn finish_whisper_window(
        &mut self,
        request: HostCallRequest,
        event: Result<usize, WhisperFailure>,
    ) -> Result<(), String> {
        let length = match event {
            Ok(length) => length,
            Err(error) => {
                return self
                    .complete_host_call(request, whisper_speech_back::failure_outcome(error));
            }
        };
        let maximum_output_bytes = self.host_request_view(request)?.maximum_output_bytes;
        let output = (length != 0)
            .then(|| {
                let value = self
                    .scheduler
                    .store_host_value(&self.whisper_window_output[..length])
                    .map_err(|error| format!("store Whisper window event: {error:?}"))?;
                BoundedValueRef::new(value, maximum_output_bytes)
                    .map_err(|error| format!("bound Whisper window event: {error:?}"))
            })
            .transpose()?;
        self.complete_host_call(
            request,
            HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output,
                failure: None,
            },
        )
    }
}


// Only exact digital silence is elided here. Unvalidated clips and quiet
// nonzero speech continue through the ordinary provider path.
fn is_silent_window(input: &[u8]) -> bool {
    use conduit_audio::{PcmChannelLayout, PcmClipView, PcmSampleRepresentation};

    let Ok(clip) = PcmClipView::decode(input) else {
        return false;
    };
    let profile = clip.profile();
    *profile.representation() == PcmSampleRepresentation::Signed16LittleEndian
        && *profile.layout() == PcmChannelLayout::Mono
        && *profile.sample_rate_hz() == 16_000
        && clip
            .frames()
            .all(|frame| frame.payload.iter().all(|byte| *byte == 0))
}

#[cfg(test)]
mod tests {
    use super::is_silent_window;
    use conduit_audio::{PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation};

    fn clip(sample_rate: u32, last_sample: i16) -> Vec<u8> {
        let header = PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            sample_rate,
            PcmChannelLayout::Mono,
            2,
            1,
            0,
            false,
        )
        .unwrap();
        let mut frame = header.encode().to_vec();
        frame.extend_from_slice(&0_i16.to_le_bytes());
        frame.extend_from_slice(&last_sample.to_le_bytes());
        conduit_audio::encode_pcm_clip(&[&frame]).unwrap()
    }

    #[test]
    fn elides_only_valid_digital_silence_in_the_selected_profile() {
        let silence = clip(16_000, 0);
        assert!(is_silent_window(&silence));
        assert!(!is_silent_window(&silence[..silence.len() - 1]));
        assert!(!is_silent_window(&clip(16_000, -1)));
        assert!(!is_silent_window(&clip(48_000, 0)));
    }
}
