//! Owns a single selected PCM capture and the exact completion awaiting admission.
use super::super::microphone_host;
use super::*;
use crate::hosted_microphone::AlsaMicrophoneAdapter;
use conduit_kernel::scheduler::HostCallCancellation;
use conduit_std_offers::{
    is_microphone_pcm_implementation, CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION,
    MICROPHONE_PCM_BLOCK_BYTES, START_MICROPHONE_PCM_OPERATION,
    STOPPABLE_MICROPHONE_PCM_IMPLEMENTATION,
};
use microphone_host::pcm::{PcmCapture, FINISH, RESUME};

impl InstalledRemoteFragment {
    pub(crate) fn retire_microphone_pcm(&mut self) -> Result<(), String> {
        if let Some(capture) = &mut self.microphone_pcm_capture {
            capture.stop_and_reap()?;
        }
        self.microphone_pcm_capture.take();
        self.prepared_microphone_pcm.take();
        Ok(())
    }

    pub(crate) fn retain_prepared_microphone(
        &mut self,
        prepared: crate::hosted_microphone::PreparedStandingPcm,
    ) {
        self.prepared_microphone_pcm = Some(prepared);
    }

    pub(crate) fn begin_microphone_pcm(
        &mut self,
        request: HostCallRequest,
        adapter: Option<&mut AlsaMicrophoneAdapter>,
        cancelled: impl FnMut() -> bool,
    ) -> Result<bool, String> {
        if !self.scheduler.host_call_is_pending(request) {
            return Err("microphone PCM request is not dispatched by this fragment".into());
        }
        let work = self.host_request_view(request)?;
        let placement = self
            .placements
            .as_deref()
            .and_then(|placements| placements.get(usize::from(request.node.0)))
            .ok_or("remote microphone PCM request has no exact placement")?;
        let autonomous =
            placement.implementation_id.as_str() == STOPPABLE_MICROPHONE_PCM_IMPLEMENTATION;
        let start_call = work.contract_id.as_str() == START_MICROPHONE_PCM_OPERATION;
        if self.microphone_pcm_capture.is_some() {
            if start_call {
                return Err("microphone capture is already open".into());
            }
            let [command] = work.input else {
                return Err("microphone PCM continuation marker is invalid".into());
            };
            let command = *command;
            let start = placement
                .host_calls
                .iter()
                .position(|call| call.contract_id.as_str() == START_MICROPHONE_PCM_OPERATION)
                .map(|index| conduit_kernel::HostCallId(index as u16));
            let capture = self
                .microphone_pcm_capture
                .as_mut()
                .expect("selected PCM capture");
            match command {
                RESUME => capture.resume(request, start)?,
                FINISH if autonomous => {
                    capture.validate_finish(request, start)?;
                    self.retire_microphone_pcm()?;
                    self.complete_host_call(
                        request,
                        HostCallOutcome {
                            disposition: HostCallDisposition::Completed,
                            output: None,
                            failure: None,
                        },
                    )?;
                }
                _ => return Err("microphone PCM continuation marker is invalid".into()),
            }
            return Ok(true);
        }
        let adapter = adapter.ok_or("microphone PCM has no initialized adapter")?;
        let valid_start = if autonomous {
            start_call && work.input.is_empty()
        } else {
            !start_call && work.input == b"capture"
        };
        if request.request.0 != 0 || !valid_start {
            return Err("microphone requires the exact initial capture request".into());
        }
        let [resource] = placement.resources.as_slice() else {
            return Err("microphone PCM requires one selected resource".into());
        };
        if resource.pool_id != adapter.resource_pool_id()
            || !is_microphone_pcm_implementation(placement.implementation_id.as_str())
            || work.maximum_output_bytes != MICROPHONE_PCM_BLOCK_BYTES
        {
            return Err("microphone PCM differs from the exact planned provider".into());
        }
        if adapter.implementation_id() != CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION {
            return Err(
                "remote microphone PCM requires the exact converted capture adapter".into(),
            );
        }
        match PcmCapture::begin(
            request,
            adapter,
            self.prepared_microphone_pcm.take(),
            cancelled,
        ) {
            Ok(stream) => self.microphone_pcm_capture = Some(stream),
            Err(error) => {
                self.complete_host_call(request, microphone_host::failure_outcome(error))?
            }
        }
        Ok(true)
    }

    pub(crate) fn poll_microphone_pcm(&mut self, cancelled: bool) -> Result<bool, String> {
        let Some(capture) = &mut self.microphone_pcm_capture else {
            return Ok(false);
        };
        let Some((request, outcome)) = capture.poll(&mut self.scheduler, cancelled)? else {
            return Ok(false);
        };
        if outcome.output.is_none() {
            self.retire_microphone_pcm()?;
        }
        self.complete_host_call(request, outcome)?;
        Ok(true)
    }
    pub(crate) fn cancel_microphone_pcm_host_call(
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
            .ok_or("standing microphone cancellation has no exact selector")?;
        if !matches!(
            operation.contract_id.as_str(),
            conduit_std_offers::MICROPHONE_PCM_OPERATION | START_MICROPHONE_PCM_OPERATION
        ) {
            return Ok(false);
        }
        let requested = self
            .microphone_pcm_capture
            .as_ref()
            .and_then(|capture| capture.pending);
        if !requested.is_some_and(|request| {
            request.node == cancellation.node
                && request.call == cancellation.call
                && request.request == cancellation.request
        }) {
            return Err(
                "standing microphone cancellation differs from its original request".into(),
            );
        }
        self.retire_microphone_pcm()?;
        self.scheduler
            .complete_host_call(
                cancellation.node,
                cancellation.request,
                HostCallOutcome {
                    disposition: HostCallDisposition::Cancelled,
                    output: None,
                    failure: None,
                },
            )
            .map_err(|error| format!("complete standing microphone cancellation: {error:?}"))?;
        Ok(true)
    }
}
