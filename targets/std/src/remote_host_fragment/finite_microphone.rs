//! Prepared microphone provider state and one bounded poll per member turn.
use super::*;
use crate::hosted_microphone::{
    FiniteCaptureSource, QualifiedRecognitionInterval, RecognitionInterval,
};
use crate::installed_std::finite_microphone_host::{FiniteMicrophoneHost, Pull, PullError};
use conduit_core::PlannedGear;
use conduit_kernel::{scheduler::HostCallCancellation, HostCallDisposition, HostCallOutcome};

pub(super) struct RemoteFiniteMicrophone {
    host: FiniteMicrophoneHost,
    source: Option<FiniteCaptureSource>,
    accepted_frames: u64,
    pending: Option<HostCallRequest>,
}

impl StdHost {
    fn finite_microphone_placement<'a>(
        &self,
        fragment: &'a PlanFragment,
    ) -> Result<Option<&'a PlannedGear>, String> {
        let mut placements = fragment.placements.iter().filter(|gear| {
            matches!(
                gear.implementation_id.as_str(),
                conduit_std_offers::FINITE_MICROPHONE_PCM_IMPLEMENTATION
                    | conduit_std_offers::CONVERTED_FINITE_MICROPHONE_PCM_IMPLEMENTATION
            )
        });
        let Some(placement) = placements.next() else {
            return Ok(None);
        };
        if placements.next().is_some() {
            return Err("a fragment can reserve only one finite microphone".into());
        }
        let adapter = self
            .microphone
            .as_ref()
            .ok_or("finite microphone placement has no initialized adapter")?;
        if placement.implementation_id.as_str() != adapter.finite_pcm_implementation_id() {
            return Err("finite microphone placement selects a different capture format".into());
        }
        Ok(Some(placement))
    }

    pub(super) fn finite_microphone_backing_bytes(
        &self,
        fragment: &PlanFragment,
    ) -> Result<usize, String> {
        match self.finite_microphone_placement(fragment)? {
            Some(_) => Ok(core::mem::size_of::<RemoteFiniteMicrophone>()
                + self.microphone.as_ref().unwrap().finite_pcm_buffer_bytes()),
            None => Ok(0),
        }
    }

    pub(super) fn prepare_remote_finite_microphone(
        &self,
        fragment: &PlanFragment,
        play: &ActivePlayIdentity,
    ) -> Result<Option<Box<RemoteFiniteMicrophone>>, String> {
        let Some(placement) = self.finite_microphone_placement(fragment)? else {
            return Ok(None);
        };
        if play.plan_id != fragment.plan_id
            || play.host_id != fragment.host_id
            || play.boot_id != fragment.boot_id
        {
            return Err("finite microphone belongs to a different Plan, Host or Boot".into());
        }
        let source = FiniteCaptureSource::bind(play, &placement.placement_id)
            .ok_or("invalid finite microphone capture identity")?;
        let adapter = self.microphone.as_ref().unwrap();
        let host =
            FiniteMicrophoneHost::prepare(adapter, source.clock()).map_err(|e| e.to_string())?;
        Ok(Some(Box::new(RemoteFiniteMicrophone {
            host,
            source: Some(source),
            accepted_frames: 0,
            pending: None,
        })))
    }

    /// Correlate a clip already bound by the capture branch with the selected
    /// producer. Clock and extent checks alone do not authenticate samples
    /// or authorize enrollment. A completed stream remains queryable until
    /// retirement, but cancelled providers cannot qualify another result.
    pub fn qualify_remote_microphone_interval(
        &self,
        fragment: &AdmittedRemoteFragment,
        interval: RecognitionInterval,
    ) -> Option<QualifiedRecognitionInterval> {
        if !fragment.matches_current_host(self.advertisement()) {
            return None;
        }
        let capture = fragment.finite_microphone.as_ref()?;
        if !interval.ends_within(capture.accepted_frames) {
            return None;
        }
        capture.source?.qualify(interval)
    }

    pub(super) fn stage_remote_finite_microphone(
        &mut self,
        fragment: &mut AdmittedRemoteFragment,
        request: HostCallRequest,
        cancelled: impl FnMut() -> bool,
    ) -> Result<bool, String> {
        let view = fragment.runtime.host_request_view(request)?;
        if view.contract_id.as_str() != conduit_std_offers::FINITE_MICROPHONE_PCM_OPERATION {
            return Ok(false);
        }
        let capture = fragment
            .finite_microphone
            .as_mut()
            .ok_or("finite microphone pull has no prepared provider")?;
        if capture.pending.is_some() {
            return Err("finite microphone already has a pending pull".into());
        }
        capture.pending = Some(request);
        self.poll_remote_finite_microphone(fragment, cancelled)?;
        Ok(true)
    }

    pub fn poll_remote_finite_microphone(
        &mut self,
        fragment: &mut AdmittedRemoteFragment,
        cancelled: impl FnMut() -> bool,
    ) -> Result<bool, String> {
        if fragment.finite_microphone.is_none() {
            return Ok(false);
        }
        if !fragment.matches_current_host(self.advertisement()) {
            return Err("finite microphone pull belongs to a different Host incarnation".into());
        }
        let Some(capture) = &mut fragment.finite_microphone else {
            unreachable!("finite microphone custody was checked");
        };
        let Some(request) = capture.pending else {
            capture.host.poll_provider_between_pulls(cancelled);
            return Ok(false);
        };
        let adapter = self
            .microphone
            .as_mut()
            .ok_or("finite microphone adapter retired")?;
        let view = fragment.runtime.host_request_view(request)?;
        let maximum = view.maximum_output_bytes;
        let mut accepted_frames = capture.accepted_frames;
        let output = match capture
            .host
            .poll(adapter, request.request, view.input, cancelled)
        {
            Ok(Pull::Pending) => return Ok(false),
            Ok(Pull::Block(bytes)) => {
                if bytes.len() > maximum as usize {
                    return Err("finite microphone block exceeds its admitted output".into());
                }
                let (header, _) = conduit_audio::PcmFrameHeader::decode_frame(bytes)
                    .map_err(|_| "invalid microphone block")?;
                if header.start_frame() != accepted_frames
                    || capture.source.map(|source| source.clock()) != Some(header.clock_id())
                {
                    return Err("microphone block is not contiguous with its producer".into());
                }
                accepted_frames = accepted_frames
                    .checked_add(u64::from(header.frame_count()))
                    .ok_or("microphone frame count overflow")?;
                Some(fragment.runtime.store_host_value(bytes)?)
            }
            Ok(Pull::Complete) => None,
            Err(PullError::Identity) => {
                return Err("finite microphone pull identity differs".into())
            }
            Err(PullError::Provider(error)) => {
                capture.source = None;
                capture.host.cancel();
                fragment.runtime.complete_host_call(
                    request,
                    crate::installed_std::microphone_host::failure_outcome(error),
                )?;
                capture.pending = None;
                return Ok(true);
            }
        };
        fragment.runtime.complete_host_call(
            request,
            HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output,
                failure: None,
            },
        )?;
        if !capture.host.acknowledge(request.request) {
            return Err("finite microphone completion acknowledgement differs".into());
        }
        capture.accepted_frames = accepted_frames;
        capture.pending = None;
        Ok(true)
    }
}

impl AdmittedRemoteFragment {
    pub(crate) fn cancel_finite_microphone_pull(
        &mut self,
        cancellation: HostCallCancellation,
    ) -> Result<bool, String> {
        let Some(capture) = &mut self.finite_microphone else {
            return Ok(false);
        };
        let Some(request) = capture.pending else {
            return Ok(false);
        };
        if (request.node, request.request, request.call)
            != (cancellation.node, cancellation.request, cancellation.call)
        {
            return Ok(false);
        }
        capture.source = None;
        capture.host.cancel();
        self.runtime.complete_host_call(
            request,
            HostCallOutcome {
                disposition: HostCallDisposition::Cancelled,
                output: None,
                failure: None,
            },
        )?;
        capture.pending = None;
        Ok(true)
    }

    pub(crate) fn retire_finite_microphone(&mut self) {
        if let Some(capture) = &mut self.finite_microphone {
            capture.source = None;
            capture.host.cancel();
            capture.pending = None;
        }
    }
}
