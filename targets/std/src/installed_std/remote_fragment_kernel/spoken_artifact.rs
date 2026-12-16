//! Artifact completion uses the exact playback PCM and the kernel's completion Sign.
use super::super::spoken_mask_backs::{self, SpokenArtifactHost};
use super::InstalledRemoteFragment;
use crate::hosted_wav_artifact::WavArtifactSelection;
use conduit_core::{bind_sign, ActivePlayIdentity, PlanFragment};
use conduit_kernel::{
    scheduler::HostCallRequest, BoundedValueRef, Failure, FailureCode, HostCallDisposition,
    HostCallOutcome, SignSink,
};

const RECEIPT_BYTES: usize = 4096;

#[derive(Default)]
pub(super) struct Artifacts {
    hosts: Vec<Option<SpokenArtifactHost>>,
    play: Option<ActivePlayIdentity>,
}

fn selected(fragment: &PlanFragment) -> usize {
    fragment
        .placements
        .iter()
        .filter(|placement| {
            placement.implementation_id.as_str()
                == conduit_std_offers::SPOKEN_ARTIFACT_IMPLEMENTATION
        })
        .count()
}

impl InstalledRemoteFragment {
    pub(crate) fn spoken_artifact_backing_bytes(
        fragment: &PlanFragment,
        destination: Option<&WavArtifactSelection>,
    ) -> Result<usize, String> {
        let count = selected(fragment);
        if count == 0 {
            return Ok(0);
        }
        let destination =
            destination.ok_or("selected spoken Mask has no installed WAV destination")?;
        let placement = fragment
            .placements
            .iter()
            .map(|placement| placement.placement_id.as_str().len())
            .max()
            .unwrap_or_default();
        destination
            .per_play_path_backing_bytes()
            .and_then(|bytes| bytes.checked_add(2 * RECEIPT_BYTES + placement + 128))
            .and_then(|bytes| bytes.checked_mul(count))
            .and_then(|bytes| {
                bytes.checked_add(
                    core::mem::size_of::<Option<SpokenArtifactHost>>() * fragment.placements.len(),
                )
            })
            .and_then(|bytes| {
                bytes.checked_add(
                    fragment.plan_id.as_str().len()
                        + fragment.host_id.as_str().len()
                        + fragment.boot_id.as_str().len()
                        + 64,
                )
            })
            .ok_or_else(|| "selected spoken artifact backing overflow".into())
    }

    pub(crate) fn prepare_spoken_artifacts(
        &mut self,
        fragment: &PlanFragment,
        play: &ActivePlayIdentity,
        destination: Option<&WavArtifactSelection>,
    ) -> Result<(), String> {
        if selected(fragment) != 0 {
            self.spoken_artifacts = Artifacts {
                hosts: spoken_mask_backs::prepare_artifact_hosts(fragment, play, destination)?,
                play: Some(play.clone()),
            };
        }
        Ok(())
    }

    pub(crate) fn complete_spoken_artifact_call(
        &mut self,
        request: HostCallRequest,
    ) -> Result<bool, String> {
        let operation = self
            .lowered
            .host_calls
            .iter()
            .find(|operation| operation.node == request.node && operation.call == request.call)
            .ok_or("spoken artifact request has no exact operation")?;
        if operation.contract_id.as_str() != conduit_std_offers::SPOKEN_ARTIFACT_OPERATION {
            return Ok(false);
        }
        if !self.scheduler.host_call_is_pending(request) {
            return Err("spoken artifact no longer owns its pending Host Call".into());
        }
        self.scheduler
            .signs()
            .ensure_capacity(1)
            .map_err(|error| format!("spoken artifact completion Sign unavailable: {error:?}"))?;
        let play = self
            .spoken_artifacts
            .play
            .as_ref()
            .ok_or("spoken artifact Play is absent")?;
        let host = self
            .spoken_artifacts
            .hosts
            .get_mut(usize::from(request.node.0))
            .and_then(Option::as_mut)
            .ok_or("spoken artifact destination is not prepared")?;
        let input = self
            .scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("read spoken artifact input: {error:?}"))?;
        let sign = bind_sign(
            &play.host_id,
            &play.boot_id,
            Some(&play.active_play_id),
            u64::from(self.scheduler.signs().next_event_sequence()),
        );
        let result = spoken_mask_backs::execute_artifact(host, input, sign.sign_id);
        let outcome = match result {
            Ok(bytes) => {
                let output = bytes
                    .map(|bytes| {
                        let value = self
                            .scheduler
                            .store_host_value(&bytes)
                            .map_err(|error| format!("store spoken artifact receipt: {error:?}"))?;
                        BoundedValueRef::new(value, operation.binding.maximum_output_bytes)
                            .map_err(|error| format!("bound spoken artifact receipt: {error:?}"))
                    })
                    .transpose()?;
                HostCallOutcome {
                    disposition: HostCallDisposition::Completed,
                    output,
                    failure: None,
                }
            }
            Err(_) => HostCallOutcome {
                disposition: HostCallDisposition::Failed,
                output: None,
                failure: Some(Failure {
                    code: FailureCode::HostCallFailed,
                    detail: 4115,
                }),
            },
        };
        self.complete_host_call(request, outcome)?;
        Ok(true)
    }

    pub(crate) fn retire_spoken_artifacts(&mut self) {
        self.spoken_artifacts = Artifacts::default();
    }
}
