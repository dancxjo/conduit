//! Completion of exact admitted voice provider calls for a remote fragment.
use super::super::{
    local_model_pending::InstalledLocalModelHost, model_host, whisper_language, whisper_speech_back,
};
use super::*;
use crate::hosted_local_model::HostedLocalModelAdapter;
use crate::hosted_speech_recognition::{PendingRecognition, WhisperFailure, WhisperSpeechAdapter};

pub(super) struct PendingWhisperWindow {
    request: HostCallRequest,
    operation: PendingRecognition,
}

pub(crate) struct RemoteLocalGeneration<'a>(InstalledLocalModelHost<'a>);

impl RemoteLocalGeneration<'_> {
    pub(crate) fn is_pending(&self) -> bool {
        self.0.is_pending()
    }

    pub(crate) fn completed_replies(&self) -> u64 {
        self.0.completed_replies()
    }
}

impl InstalledRemoteFragment {
    pub(crate) fn prepare_remote_local_generation<'a>(
        &self,
        adapter: Option<&'a mut (dyn HostedLocalModelAdapter + 'static)>,
    ) -> Result<RemoteLocalGeneration<'a>, String> {
        InstalledLocalModelHost::prepare(adapter, &self.placements, &self.vision_active_play_id)
            .map(RemoteLocalGeneration)
    }

    pub(crate) fn poll_remote_local_generation(
        &mut self,
        generation: &mut RemoteLocalGeneration<'_>,
        stopped: impl Fn() -> bool,
    ) -> Result<(), String> {
        generation.0.poll(
            &mut self.scheduler,
            &self.placements,
            &mut self.model_output_buffer,
            stopped,
        )
    }

    pub(crate) fn begin_remote_local_generation(
        &mut self,
        generation: &mut RemoteLocalGeneration<'_>,
        request: HostCallRequest,
    ) -> Result<bool, String> {
        let work = self.host_request_view(request)?;
        if work.contract_id.as_str() != conduit_ai::LOCAL_MODEL_OPERATION {
            return Ok(false);
        }
        if !self.scheduler.host_call_is_pending(request) {
            return Err("remote generation is not dispatched by this fragment".into());
        }
        let maximum_output_bytes = work.maximum_output_bytes;
        let placement = &self.placements[usize::from(request.node.0)];
        let input = self
            .scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("read remote generation input: {error:?}"))?;
        let completion = generation.0.execute(
            request,
            maximum_output_bytes,
            placement,
            input,
            &mut self.model_output_buffer,
        )?;
        if let Some(completion) = completion {
            self.finish_remote_generation(request, maximum_output_bytes, completion)?;
        }
        Ok(true)
    }

    fn finish_remote_generation(
        &mut self,
        request: HostCallRequest,
        maximum_output_bytes: u32,
        completion: model_host::ModelHostCompletion,
    ) -> Result<(), String> {
        let output = if completion.has_output() {
            let value = self
                .scheduler
                .store_host_value(&self.model_output_buffer)
                .map_err(|error| format!("store remote generation output: {error:?}"))?;
            Some(
                BoundedValueRef::new(value, maximum_output_bytes)
                    .map_err(|error| format!("bound remote generation output: {error:?}"))?,
            )
        } else {
            None
        };
        self.complete_host_call(request, completion.outcome(output))
    }

    pub(crate) fn begin_whisper_window(
        &mut self,
        request: HostCallRequest,
        adapter: Option<&mut WhisperSpeechAdapter>,
        cancelled: impl FnMut() -> bool,
    ) -> Result<bool, String> {
        let work = self.host_request_view(request)?;
        if work.contract_id.as_str() != conduit_std_offers::WHISPER_WINDOWS_OPERATION {
            return Ok(false);
        }
        if !self.scheduler.host_call_is_pending(request) {
            return Err("remote Whisper window is not dispatched by this fragment".into());
        }
        if self.pending_whisper_window.is_some() {
            return Err("remote fragment already has an in-flight Whisper window".into());
        }
        self.validate_whisper_window(request, work.maximum_output_bytes)?;
        let language = self.whisper_languages.get(request.node)?;
        let result = adapter
            .ok_or(WhisperFailure::MissingProvider)
            .and_then(|adapter| {
                language.validate_provider(adapter)?;
                adapter.begin_clip(work.input, language.request(), cancelled)
            });
        match result {
            Ok(operation) => {
                self.pending_whisper_window = Some(PendingWhisperWindow { request, operation });
            }
            Err(error) => self.finish_whisper_window(request, Err(error))?,
        }
        Ok(true)
    }

    pub(crate) fn poll_whisper_window(
        &mut self,
        adapter: Option<&mut WhisperSpeechAdapter>,
        cancelled: bool,
    ) -> Result<(), String> {
        let Some(pending) = self.pending_whisper_window.as_mut() else {
            return Ok(());
        };
        let request = pending.request;
        let result = match adapter {
            Some(adapter) => adapter.poll_recognition(&mut pending.operation, cancelled),
            None => Err(WhisperFailure::MissingProvider),
        };
        let event = match result {
            Ok(None) => return Ok(()),
            Ok(Some(encoded)) => conduit_tongues::recognition_result_to_window_event(&encoded)
                .map_err(|_| WhisperFailure::OutputOverflow),
            Err(error) => Err(error),
        };
        self.pending_whisper_window.take();
        self.finish_whisper_window(request, event)
    }

    fn finish_whisper_window(
        &mut self,
        request: HostCallRequest,
        event: Result<Option<Vec<u8>>, WhisperFailure>,
    ) -> Result<(), String> {
        let outcome = self.whisper_outcome(
            event,
            conduit_tongues::MAXIMUM_RECOGNITION_EVENT_BYTES as u32,
        )?;
        self.complete_host_call(request, outcome)
    }

    fn validate_whisper_window(
        &self,
        request: HostCallRequest,
        maximum_output_bytes: u32,
    ) -> Result<(), String> {
        if request.input.admitted_bytes != conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32
            || maximum_output_bytes != conduit_tongues::MAXIMUM_RECOGNITION_EVENT_BYTES as u32
            || !matches!(
                self.scheduler.drivers().get(usize::from(request.node.0)),
                Some(super::super::InstalledBack::WhisperSpeech(_))
            )
        {
            return Err("remote Whisper window differs from its planned operation".into());
        }
        Ok(())
    }

    fn whisper_outcome(
        &mut self,
        recognition: Result<Option<Vec<u8>>, WhisperFailure>,
        maximum_output_bytes: u32,
    ) -> Result<HostCallOutcome, String> {
        let encoded = match recognition {
            Ok(encoded) => encoded,
            Err(error) => return Ok(whisper_speech_back::failure_outcome(error)),
        };
        let output = encoded
            .as_deref()
            .map(|bytes| {
                let value = self
                    .scheduler
                    .store_host_value(bytes)
                    .map_err(|error| format!("store remote Whisper recognition: {error:?}"))?;
                BoundedValueRef::new(value, maximum_output_bytes)
                    .map_err(|error| format!("bound remote Whisper recognition: {error:?}"))
            })
            .transpose()?;
        Ok(HostCallOutcome {
            disposition: HostCallDisposition::Completed,
            output,
            failure: None,
        })
    }

    pub(crate) fn complete_voice_provider_host_call<F>(
        &mut self,
        request: HostCallRequest,
        speech_recognition: Option<&mut crate::hosted_speech_recognition::WhisperSpeechAdapter>,
        mut local_model: Option<
            &mut (dyn crate::hosted_local_model::HostedLocalModelAdapter + 'static),
        >,
        cancelled: F,
    ) -> Result<bool, String>
    where
        F: Fn() -> bool + Copy,
    {
        let operation = self
            .lowered
            .host_calls
            .iter()
            .find(|operation| operation.node == request.node && operation.call == request.call)
            .ok_or_else(|| "remote host request has no lowered contract identity".to_string())?;
        #[cfg(all(
            feature = "native-model-backing",
            target_os = "linux",
            target_arch = "x86_64",
            target_env = "gnu"
        ))]
        if operation.contract_id.as_str() == conduit_std_offers::RYAN_STREAM_OPERATION {
            super::super::ryan_speech_host::complete(
                operation,
                request,
                &mut self.scheduler,
                &mut self.ryan,
                cancelled,
            )?;
            return Ok(true);
        }
        let contract = operation.contract_id.as_str();
        let maximum_output_bytes = operation.binding.maximum_output_bytes;
        let input = self
            .scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("read remote voice host input: {error:?}"))?;
        let outcome = if matches!(
            contract,
            conduit_std_offers::WHISPER_SPEECH_OPERATION
                | conduit_std_offers::WHISPER_CLIP_SPEECH_OPERATION
                | conduit_std_offers::WHISPER_WINDOWS_OPERATION
        ) {
            if contract == conduit_std_offers::WHISPER_WINDOWS_OPERATION {
                self.validate_whisper_window(request, maximum_output_bytes)?;
            }
            let language = self.whisper_languages.get(request.node)?;
            let recognition = if contract == conduit_std_offers::WHISPER_WINDOWS_OPERATION {
                whisper_language::execute_window(speech_recognition, language, input, cancelled)
            } else {
                whisper_language::execute(speech_recognition, language, contract, input, cancelled)
                    .map(Some)
            };
            self.whisper_outcome(recognition, maximum_output_bytes)?
        } else if contract == conduit_ai::LOCAL_MODEL_OPERATION {
            let placement = self
                .placements
                .get(usize::from(request.node.0))
                .ok_or_else(|| "remote model request has no exact placement".to_string())?;
            let completion = if cancelled() {
                if let Some(adapter) = local_model.as_mut() {
                    (*adapter).cancel_stream();
                }
                model_host::ModelHostCompletion::Cancelled
            } else {
                let completion = model_host::execute(
                    contract,
                    placement,
                    input,
                    (self.vision_active_play_id.as_str(), request.request),
                    local_model.as_mut().map(|adapter| {
                        &mut **adapter
                            as &mut (dyn crate::hosted_local_model::HostedLocalModelAdapter
                                      + 'static)
                    }),
                    &mut self.model_output_buffer,
                )?;
                if cancelled() {
                    if let Some(adapter) = local_model.as_mut() {
                        (*adapter).cancel_stream();
                    }
                    model_host::ModelHostCompletion::Cancelled
                } else {
                    completion
                }
            };
            let output = if completion.has_output() {
                let value = self
                    .scheduler
                    .store_host_value(&self.model_output_buffer)
                    .map_err(|error| format!("store remote model output: {error:?}"))?;
                Some(
                    BoundedValueRef::new(value, maximum_output_bytes)
                        .map_err(|error| format!("bound remote model output: {error:?}"))?,
                )
            } else {
                None
            };
            completion.outcome(output)
        } else {
            return Ok(false);
        };
        self.complete_host_call(request, outcome)?;
        Ok(true)
    }
}

#[cfg(all(
    feature = "native-model-backing",
    target_os = "linux",
    target_arch = "x86_64",
    target_env = "gnu"
))]
pub(super) fn prepare_ryan_sessions(
    fragment: &PlanFragment,
    lowered: &LoweredPlanFragment,
    provider: Option<&crate::native_model_backing::ryan_provider::RyanBodyProvider>,
) -> Result<super::super::ryan_speech_host::Sessions, String> {
    use sha2::{Digest, Sha256};
    fragment
        .placements
        .iter()
        .filter(|placement| {
            placement.implementation_id.as_str() == conduit_std_offers::RYAN_STREAM_IMPLEMENTATION
        })
        .map(|placement| {
            let provider =
                provider.ok_or("remote fragment selected Ryan without a prepared voice")?;
            let node = lowered
                .identity
                .node_for_placement(&placement.placement_id)
                .ok_or("remote Ryan placement has no exact lowered node")?;
            let digest = Sha256::digest(placement.placement_id.as_str().as_bytes());
            let clock = u64::from_le_bytes(digest[..8].try_into().expect("clock digest"));
            Ok((node, provider.start(placement, clock)?))
        })
        .collect()
}
