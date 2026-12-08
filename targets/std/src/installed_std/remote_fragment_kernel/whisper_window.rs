//! One dispatched Whisper window owned by its installed remote fragment.
use super::super::whisper_speech_back;
use super::*;
use crate::hosted_speech_recognition::{
    PendingRecognition, WhisperFailure, WhisperSpeechAdapter, WhisperTranscript,
};
use conduit_kernel::scheduler::HostCallCancellation;

pub(super) struct PendingWhisperWindow {
    request: HostCallRequest,
    operation: Option<PendingRecognition>,
    output: WindowOutput,
}

#[derive(Clone, Copy)]
enum WindowOutput {
    Events,
    CommittedClips,
}

impl WindowOutput {
    fn for_operation(operation: &str) -> Option<Self> {
        match operation {
            conduit_std_offers::WHISPER_WINDOWS_OPERATION => Some(Self::Events),
            conduit_std_offers::WHISPER_COMMITTED_CLIPS_OPERATION => Some(Self::CommittedClips),
            _ => None,
        }
    }

    fn maximum_bytes(self) -> u32 {
        match self {
            Self::Events => conduit_tongues::MAXIMUM_RECOGNITION_EVENT_BYTES as u32,
            Self::CommittedClips => conduit_tongues::MAXIMUM_COMMITTED_CLIP_TURN_BYTES,
        }
    }

    fn encode(
        self,
        clip: &[u8],
        result: WhisperTranscript<'_>,
        output: &mut Vec<u8>,
    ) -> Result<bool, WhisperFailure> {
        match self {
            Self::Events => {
                let event = conduit_tongues::encode_window_event(result.into_result()?)
                    .map_err(|_| WhisperFailure::OutputOverflow)?;
                output.clear();
                let Some(event) = event else {
                    return Ok(false);
                };
                if event.len() > output.capacity() {
                    return Err(WhisperFailure::OutputOverflow);
                }
                output.extend_from_slice(&event);
                Ok(true)
            }
            Self::CommittedClips => conduit_tongues::encode_recognized_clip_transcript_into(
                clip,
                &result.audio_sha256,
                result.audio_extent_bytes,
                result.provider,
                result.text,
                output,
            )
            .map_err(|error| match error {
                conduit_tongues::ClipCommitRefusal::InvalidClip => WhisperFailure::InvalidClip,
                conduit_tongues::ClipCommitRefusal::OutputBound => WhisperFailure::OutputOverflow,
                _ => WhisperFailure::InvalidProvider,
            }),
        }
    }
}

impl InstalledRemoteFragment {
    pub(super) fn whisper_output_preparation_bytes(fragment: &PlanFragment) -> usize {
        fragment
            .placements
            .iter()
            .find_map(|placement| {
                let output = match placement.implementation_id.as_str() {
                    conduit_std_offers::WHISPER_WINDOWS_IMPLEMENTATION => WindowOutput::Events,
                    conduit_std_offers::WHISPER_COMMITTED_CLIPS_IMPLEMENTATION => {
                        WindowOutput::CommittedClips
                    }
                    _ => return None,
                };
                Some(output.maximum_bytes() as usize)
            })
            .unwrap_or_default()
    }

    pub(crate) fn prepare_whisper_window_worker(
        &mut self,
        fragment: &PlanFragment,
        adapter: Option<&WhisperSpeechAdapter>,
        ledger: Option<&crate::kernel_preparation::KernelResourceLedger>,
    ) -> Result<(), String> {
        let mut selected = fragment.placements.iter().filter(|gear| {
            matches!(
                gear.implementation_id.as_str(),
                conduit_std_offers::WHISPER_WINDOWS_IMPLEMENTATION
                    | conduit_std_offers::WHISPER_COMMITTED_CLIPS_IMPLEMENTATION
            )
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
        let language = self.whisper_languages.get(node)?;
        language
            .validate_standing_provider(adapter)
            .map_err(|error| format!("validate Whisper Language: {error:?}"))?;
        let output = match gear.implementation_id.as_str() {
            conduit_std_offers::WHISPER_WINDOWS_IMPLEMENTATION => WindowOutput::Events,
            _ => WindowOutput::CommittedClips,
        };
        self.whisper_output = Vec::with_capacity(output.maximum_bytes() as usize);
        use crate::hosted_speech_recognition::WhisperWindowWorker;
        let capacity = conduit_audio::MAXIMUM_PCM_CLIP_BYTES;
        let worker = match ledger {
            #[cfg(target_os = "linux")]
            Some(ledger) => WhisperWindowWorker::prepare_on_image(
                adapter,
                language.request(),
                capacity,
                ledger,
            )?,
            #[cfg(not(target_os = "linux"))]
            Some(_) => return Err("selected IMAGE requires a Linux Whisper launch worker".into()),
            None => WhisperWindowWorker::prepare(adapter, language.request(), capacity)?,
        };
        self.whisper_window_worker = Some(worker);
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
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<bool, String> {
        let work = self.host_request_view(request)?;
        let Some(output) = WindowOutput::for_operation(work.contract_id.as_str()) else {
            return Ok(false);
        };
        if self.pending_whisper_window.is_some()
            || !self.scheduler.host_call_is_pending(request)
            || request.input.admitted_bytes != conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32
            || work.maximum_output_bytes != output.maximum_bytes()
        {
            return Err("Whisper window differs from the fragment's admitted request".into());
        }
        let input = self
            .scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("read Whisper window input: {error:?}"))?;
        let result = adapter
            .ok_or(WhisperFailure::MissingProvider)
            .and_then(|adapter| {
                if cancelled() {
                    return Err(WhisperFailure::Cancelled);
                }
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
                    output,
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
        let output = pending.output;
        let input = self
            .scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("read Whisper window input: {error:?}"))?;
        let event = match adapter {
            Some(adapter) => adapter.poll_recognition_with(
                pending.operation.as_mut().expect("Whisper launch finished"),
                false,
                |result| output.encode(input, result, &mut self.whisper_output),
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
        if WindowOutput::for_operation(operation.contract_id.as_str()).is_none() {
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
        event: Result<bool, WhisperFailure>,
    ) -> Result<(), String> {
        let has_output = match event {
            Ok(has_output) => has_output,
            Err(error) => {
                return self
                    .complete_host_call(request, whisper_speech_back::failure_outcome(error));
            }
        };
        let maximum_output_bytes = self.host_request_view(request)?.maximum_output_bytes;
        let output = has_output
            .then(|| {
                let value = self
                    .scheduler
                    .store_host_value(&self.whisper_output)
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
