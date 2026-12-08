//! One dispatched Whisper window owned by its installed remote fragment.
use super::super::whisper_speech_back;
use super::*;
use crate::hosted_speech_recognition::{PendingRecognition, WhisperFailure, WhisperSpeechAdapter};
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
        let language = self.whisper_languages.get(node)?;
        language
            .validate_provider(adapter)
            .map_err(|error| format!("validate Whisper Language: {error:?}"))?;
        self.whisper_window_worker = Some(
            crate::hosted_speech_recognition::WhisperWindowWorker::prepare(
                adapter,
                language.request().clone(),
                conduit_audio::MAXIMUM_PCM_CLIP_BYTES,
            )?,
        );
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
        let result = match adapter {
            Some(adapter) => adapter.poll_recognition(
                pending.operation.as_mut().expect("Whisper launch finished"),
                false,
            ),
            None => Err(WhisperFailure::MissingProvider),
        };
        let event = match result {
            Ok(None) => return Ok(false),
            Ok(Some(encoded)) => conduit_tongues::recognition_result_to_window_event(&encoded)
                .map_err(|_| WhisperFailure::OutputOverflow),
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
        event: Result<Option<Vec<u8>>, WhisperFailure>,
    ) -> Result<(), String> {
        let event = match event {
            Ok(event) => event,
            Err(error) => {
                return self
                    .complete_host_call(request, whisper_speech_back::failure_outcome(error));
            }
        };
        let output = event
            .as_deref()
            .map(|bytes| {
                let value = self
                    .scheduler
                    .store_host_value(bytes)
                    .map_err(|error| format!("store Whisper window event: {error:?}"))?;
                BoundedValueRef::new(
                    value,
                    conduit_tongues::MAXIMUM_RECOGNITION_EVENT_BYTES as u32,
                )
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
