//! Bounded capture owned by the admitted fragment while its other Cords advance.
use super::super::microphone_host;
use super::*;
use crate::hosted_microphone::{AlsaMicrophoneAdapter, MicrophoneFailure, PendingCapture};
use conduit_std_offers::{
    CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION, MICROPHONE_CLIP_OPERATION,
    MICROPHONE_CLIP_SEQUENCE_IMPLEMENTATION, MICROPHONE_CLIP_SEQUENCE_OPERATION,
};

pub(super) struct RemoteCapture {
    request: HostCallRequest,
    pending: PendingCapture,
    clock: u64,
    maximum_output_bytes: u32,
}

impl InstalledRemoteFragment {
    pub(crate) fn begin_microphone_provider_host_call(
        &mut self,
        request: HostCallRequest,
        microphone: Option<&mut AlsaMicrophoneAdapter>,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<bool, String> {
        let work = self.host_request_view(request)?;
        let sequence = match work.contract_id.as_str() {
            conduit_std_offers::MICROPHONE_PCM_OPERATION => {
                return self.begin_microphone_pcm(request, microphone, cancelled);
            }
            MICROPHONE_CLIP_SEQUENCE_OPERATION => true,
            MICROPHONE_CLIP_OPERATION => false,
            _ => return Ok(false),
        };
        if self.microphone_capture.is_some() || self.microphone_pcm_capture.is_some() {
            return Err("remote fragment already has an in-flight microphone capture".into());
        }
        let placement = self
            .placements
            .get(usize::from(request.node.0))
            .ok_or("remote microphone request has no exact placement")?;
        let adapter = microphone.ok_or("microphone clip request has no initialized adapter")?;
        let implementation = if sequence {
            if placement.implementation_id.as_str() != MICROPHONE_CLIP_SEQUENCE_IMPLEMENTATION {
                return Err("remote microphone sequence has no selected Back".into());
            }
            CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION
        } else {
            placement.implementation_id.as_str()
        };
        microphone_host::validate_request(work.input, implementation, adapter)?;
        let [resource] = placement.resources.as_slice() else {
            return Err("remote capture requires one selected microphone".into());
        };
        if resource.pool_id != adapter.resource_pool_id() {
            return Err("remote capture provider differs from the selected microphone".into());
        }
        let maximum_output_bytes = work.maximum_output_bytes;
        match adapter.begin_capture(&mut cancelled) {
            Ok(pending) => {
                self.microphone_capture = Some(RemoteCapture {
                    request,
                    pending,
                    clock: u64::from(request.request.0) + 1,
                    maximum_output_bytes,
                });
            }
            Err(error) => self.complete_capture(request, maximum_output_bytes, Err(error))?,
        }
        Ok(true)
    }

    pub(crate) fn poll_microphone_provider_host_call(
        &mut self,
        microphone: Option<&mut AlsaMicrophoneAdapter>,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<bool, String> {
        if self.microphone_pcm_capture.is_some() {
            return self.poll_microphone_pcm(cancelled());
        }
        let Some(capture) = self.microphone_capture.as_mut() else {
            return Ok(false);
        };
        let result = if cancelled() {
            Err(MicrophoneFailure::Cancelled)
        } else {
            let Some(adapter) = microphone else {
                self.microphone_capture.take();
                return Err("pending remote capture lost its selected microphone".into());
            };
            match adapter.poll_capture_clip(&mut capture.pending, capture.clock, cancelled) {
                Ok(None) => return Ok(false),
                Ok(Some(clip)) => Ok(clip),
                Err(error) => Err(error),
            }
        };
        let capture = self.microphone_capture.take().expect("polled capture");
        self.complete_capture(capture.request, capture.maximum_output_bytes, result)?;
        Ok(true)
    }

    fn complete_capture(
        &mut self,
        request: HostCallRequest,
        maximum_output_bytes: u32,
        capture: Result<Vec<u8>, MicrophoneFailure>,
    ) -> Result<(), String> {
        let outcome = match capture {
            Ok(clip) if clip.len() <= maximum_output_bytes as usize => {
                let value = self
                    .scheduler
                    .store_host_value(&clip)
                    .map_err(|error| format!("store remote microphone clip: {error:?}"))?;
                HostCallOutcome {
                    disposition: HostCallDisposition::Completed,
                    output: Some(
                        BoundedValueRef::new(value, maximum_output_bytes)
                            .map_err(|error| format!("bound remote microphone clip: {error:?}"))?,
                    ),
                    failure: None,
                }
            }
            Ok(_) => microphone_host::failure_outcome(MicrophoneFailure::OutputOverflow),
            Err(error) => microphone_host::failure_outcome(error),
        };
        self.complete_host_call(request, outcome)
    }

    pub(crate) fn retire_microphone_capture(&mut self) {
        self.microphone_capture.take();
        self.microphone_pcm_capture.take();
    }

    pub(crate) fn microphone_capture_pending(&self) -> bool {
        self.microphone_capture.is_some()
            || self.microphone_pcm_capture.as_ref().is_some_and(|capture| capture.pending.is_some())
    }
}
