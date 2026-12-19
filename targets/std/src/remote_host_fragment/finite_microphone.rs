//! Prepared microphone provider state and one bounded poll per member turn.
use super::*;
use crate::installed_std::finite_microphone_host::{FiniteMicrophoneHost, Pull, PullError};
use conduit_core::PlannedGear;
use conduit_kernel::{scheduler::HostCallCancellation, HostCallDisposition, HostCallOutcome};
use conduit_std_offers::STOPPABLE_MICROPHONE_PCM_IMPLEMENTATION;
use sha2::{Digest, Sha256};

pub(super) fn is_pcm_pull(contract: &str) -> bool {
    matches!(
        contract,
        conduit_std_offers::FINITE_MICROPHONE_PCM_OPERATION
            | conduit_std_offers::START_MICROPHONE_PCM_OPERATION
            | conduit_std_offers::MICROPHONE_PCM_OPERATION
    )
}

pub(super) struct RemoteFiniteMicrophone {
    host: FiniteMicrophoneHost,
    pending: Option<HostCallRequest>,
    standing: bool,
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
                    | STOPPABLE_MICROPHONE_PCM_IMPLEMENTATION
            )
        });
        let Some(placement) = placements.next() else {
            return Ok(None);
        };
        if placements.next().is_some() {
            return Err("a fragment can reserve only one microphone PCM capture".into());
        }
        let adapter = self
            .microphone
            .as_ref()
            .ok_or("finite microphone placement has no initialized adapter")?;
        let implementation = placement.implementation_id.as_str();
        let compatible = if implementation == STOPPABLE_MICROPHONE_PCM_IMPLEMENTATION {
            adapter.capture_format() == crate::hosted_microphone::AlsaMicrophoneFormat::AlsaPlug
        } else {
            implementation == adapter.finite_pcm_implementation_id()
        };
        if !compatible {
            return Err("finite microphone placement selects a different capture format".into());
        }
        Ok(Some(placement))
    }

    pub(super) fn finite_microphone_backing_bytes(
        &self,
        fragment: &PlanFragment,
    ) -> Result<usize, String> {
        match self.finite_microphone_placement(fragment)? {
            Some(placement)
                if placement.implementation_id.as_str()
                    == STOPPABLE_MICROPHONE_PCM_IMPLEMENTATION =>
            {
                Ok(core::mem::size_of::<RemoteFiniteMicrophone>()
                    + crate::hosted_microphone::AlsaMicrophoneAdapter::standing_pcm_buffer_bytes())
            }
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
        let mut clock = Sha256::new();
        clock.update(b"conduit/finite-microphone-clock@1\0");
        for identity in [
            play.active_play_id.as_str(),
            placement.placement_id.as_str(),
        ] {
            clock.update((identity.len() as u64).to_le_bytes());
            clock.update(identity.as_bytes());
        }
        let digest = clock.finalize();
        let clock = u64::from_le_bytes(digest[..8].try_into().expect("eight clock bytes")).max(1);
        let adapter = self.microphone.as_ref().unwrap();
        let standing =
            placement.implementation_id.as_str() == STOPPABLE_MICROPHONE_PCM_IMPLEMENTATION;
        let host = if standing {
            FiniteMicrophoneHost::prepare_standing(adapter, clock)
        } else {
            FiniteMicrophoneHost::prepare(adapter, clock)
        }
        .map_err(|e| e.to_string())?;
        Ok(Some(Box::new(RemoteFiniteMicrophone {
            host,
            pending: None,
            standing,
        })))
    }

    pub(super) fn stage_remote_finite_microphone(
        &mut self,
        fragment: &mut AdmittedRemoteFragment,
        request: HostCallRequest,
        cancelled: impl FnMut() -> bool,
    ) -> Result<bool, String> {
        let view = fragment.runtime.host_request_view(request)?;
        if !is_pcm_pull(view.contract_id.as_str()) {
            return Ok(false);
        }
        if !fragment.runtime.host_call_is_pending(request) {
            return Err("microphone pull no longer belongs to a dispatched Host Call".into());
        }
        let capture = fragment
            .finite_microphone
            .as_mut()
            .ok_or("finite microphone pull has no prepared provider")?;
        let operation = match (capture.standing, request.request.0) {
            (false, _) => conduit_std_offers::FINITE_MICROPHONE_PCM_OPERATION,
            (true, 0) => conduit_std_offers::START_MICROPHONE_PCM_OPERATION,
            (true, _) => conduit_std_offers::MICROPHONE_PCM_OPERATION,
        };
        if view.contract_id.as_str() != operation {
            return Err("microphone pull differs from the selected capture operation".into());
        }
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
            return Ok(false);
        };
        let adapter = self
            .microphone
            .as_mut()
            .ok_or("finite microphone adapter retired")?;
        let view = fragment.runtime.host_request_view(request)?;
        let maximum = view.maximum_output_bytes;
        let output = match capture
            .host
            .poll(adapter, request.request, view.input, cancelled)
        {
            Ok(Pull::Pending) => return Ok(false),
            Ok(Pull::Block(bytes)) => {
                if bytes.len() > maximum as usize {
                    return Err("finite microphone block exceeds its admitted output".into());
                }
                Some(fragment.runtime.store_host_value(bytes)?)
            }
            Ok(Pull::Complete) => None,
            Err(PullError::Identity) => {
                return Err("finite microphone pull identity differs".into());
            }
            Err(PullError::Provider(error)) => {
                capture.host.cancel().map_err(|error| error.to_string())?;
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
        capture.host.cancel().map_err(|error| error.to_string())?;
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

    pub(crate) fn retire_finite_microphone(&mut self) -> Result<(), String> {
        if let Some(capture) = &mut self.finite_microphone {
            capture.host.cancel().map_err(|error| error.to_string())?;
            capture.pending = None;
        }
        Ok(())
    }
}
