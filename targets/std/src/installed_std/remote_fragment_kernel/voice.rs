//! Completion of exact admitted voice provider calls for a remote fragment.
use super::super::{model_host, whisper_language, whisper_speech_back};
use super::*;

impl InstalledRemoteFragment {
    pub(crate) fn begin_bounded_ryan_reply(
        &mut self,
        request: HostCallRequest,
        cancelled: impl Fn() -> bool,
    ) -> Result<bool, String> {
        #[cfg(all(
            feature = "native-model-backing",
            target_os = "linux",
            target_arch = "x86_64",
            target_env = "gnu"
        ))]
        {
            self.dispatch_ryan_reply_segment(request, cancelled)
        }
        #[cfg(not(all(
            feature = "native-model-backing",
            target_os = "linux",
            target_arch = "x86_64",
            target_env = "gnu"
        )))]
        {
            let _ = (request, cancelled);
            Ok(false)
        }
    }

    pub(crate) fn poll_bounded_ryan_reply(
        &mut self,
        cancelled: impl Fn() -> bool,
    ) -> Result<bool, String> {
        #[cfg(all(
            feature = "native-model-backing",
            target_os = "linux",
            target_arch = "x86_64",
            target_env = "gnu"
        ))]
        {
            self.progress_ryan_reply_segment(cancelled)
        }
        #[cfg(not(all(
            feature = "native-model-backing",
            target_os = "linux",
            target_arch = "x86_64",
            target_env = "gnu"
        )))]
        {
            let _ = cancelled;
            Ok(false)
        }
    }

    pub(crate) fn cancel_bounded_ryan_reply(
        &mut self,
        cancellation: conduit_kernel::scheduler::HostCallCancellation,
    ) -> Result<bool, String> {
        #[cfg(all(
            feature = "native-model-backing",
            target_os = "linux",
            target_arch = "x86_64",
            target_env = "gnu"
        ))]
        {
            self.cancel_ryan_reply_segment(cancellation)
        }
        #[cfg(not(all(
            feature = "native-model-backing",
            target_os = "linux",
            target_arch = "x86_64",
            target_env = "gnu"
        )))]
        {
            let _ = cancellation;
            Ok(false)
        }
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
        if matches!(
            operation.contract_id.as_str(),
            conduit_std_offers::RYAN_STREAM_OPERATION
                | conduit_std_offers::RYAN_REPLY_STREAM_OPERATION
        ) {
            super::ryan::complete(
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
        ) {
            let recognition = whisper_language::execute(
                speech_recognition,
                self.whisper_languages.get(request.node)?,
                contract,
                input,
                cancelled,
            );
            match recognition {
                Ok(encoded) => {
                    let value = self
                        .scheduler
                        .store_host_value(&encoded)
                        .map_err(|error| format!("store remote Whisper recognition: {error:?}"))?;
                    HostCallOutcome {
                        disposition: HostCallDisposition::Completed,
                        output: Some(BoundedValueRef::new(value, maximum_output_bytes).map_err(
                            |error| format!("bound remote Whisper recognition: {error:?}"),
                        )?),
                        failure: None,
                    }
                }
                Err(failure) => whisper_speech_back::failure_outcome(failure),
            }
        } else if contract == conduit_ai::LOCAL_MODEL_OPERATION {
            let placement = self
                .placements
                .as_deref()
                .and_then(|placements| placements.get(usize::from(request.node.0)))
                .ok_or_else(|| "remote model request has no exact placement".to_string())?;
            let completion = if cancelled() {
                if let Some(adapter) = local_model.as_mut() {
                    (*adapter).cancel_stream();
                }
                model_host::ModelHostCompletion::Cancelled
            } else {
                let play = self
                    .provider_play_id
                    .as_ref()
                    .ok_or("remote model request has no prepared Play identity")?;
                let completion = model_host::execute(
                    contract,
                    placement,
                    input,
                    (play.as_str(), request.request),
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
