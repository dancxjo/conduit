//! Owns a single selected PCM capture and the exact completion awaiting admission.
use super::super::{microphone_host, microphone_pcm_back::CaptureSchedule};
use super::*;
use crate::hosted_microphone::AlsaMicrophoneAdapter;
use conduit_std_offers::{
    CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION, MICROPHONE_PCM_BLOCK_BYTES,
    MICROPHONE_PCM_IMPLEMENTATION,
};
use microphone_host::pcm::PcmCapture;

impl InstalledRemoteFragment {
    pub(super) fn begin_microphone_pcm(
        &mut self,
        request: HostCallRequest,
        adapter: Option<&mut AlsaMicrophoneAdapter>,
        cancelled: impl FnMut() -> bool,
    ) -> Result<bool, String> {
        if !self.scheduler.host_call_is_pending(request) {
            return Err("microphone PCM request is not dispatched by this fragment".into());
        }
        let work = self.host_request_view(request)?;
        if self.microphone_pcm_capture.is_some() {
            let exact_marker = work.input == [0];
            let capture = self
                .microphone_pcm_capture
                .as_mut()
                .expect("selected PCM capture");
            if !exact_marker {
                return Err("microphone PCM continuation marker is invalid".into());
            }
            capture.resume(request)?;
            return Ok(true);
        }
        if self.microphone_capture.is_some() {
            return Err("microphone PCM requires an idle provider".into());
        }
        let placement = &self.placements[usize::from(request.node.0)];
        let adapter = adapter.ok_or("microphone PCM has no initialized adapter")?;
        let schedule = CaptureSchedule::from_placement(placement)?;
        let start = schedule
            .start(request.request)
            .ok_or("remote microphone PCM has no scheduled capture start")?;
        if start.window == 0 {
            microphone_host::validate_request(
                work.input,
                CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION,
                adapter,
            )?;
        } else if work.input != [0] {
            return Err("microphone PCM continuation marker is invalid".into());
        }
        let [resource] = placement.resources.as_slice() else {
            return Err("microphone PCM requires one selected resource".into());
        };
        if resource.pool_id != adapter.resource_pool_id()
            || placement.implementation_id.as_str() != MICROPHONE_PCM_IMPLEMENTATION
            || work.maximum_output_bytes != MICROPHONE_PCM_BLOCK_BYTES
        {
            return Err("microphone PCM differs from the exact planned provider".into());
        }
        if adapter.implementation_id() != CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION {
            return Err(
                "remote microphone PCM requires the exact converted capture adapter".into(),
            );
        }
        match PcmCapture::begin(request, adapter, start, cancelled) {
            Ok(stream) => self.microphone_pcm_capture = Some(stream),
            Err(error) => {
                self.complete_host_call(request, microphone_host::failure_outcome(error))?
            }
        }
        Ok(true)
    }

    pub(super) fn poll_microphone_pcm(&mut self, cancelled: bool) -> Result<bool, String> {
        let capture = self
            .microphone_pcm_capture
            .as_mut()
            .expect("selected PCM capture");
        let Some((request, outcome)) = capture.poll(&mut self.scheduler, cancelled)? else {
            return Ok(false);
        };
        if outcome.output.is_none() {
            self.microphone_pcm_capture.take();
        }
        self.complete_host_call(request, outcome)?;
        Ok(true)
    }
}
