//! Prepare exact WAV destinations before starting the ordinary Body Play.
use super::*;
use crate::hosted_wav_artifact::{WavArtifactSelection, WavArtifactSession};
use conduit_body::BodyPlayIdentity;
use conduit_kernel::NodeId;

pub(super) fn supports(operation: &LoweredHostCall) -> bool {
    operation.contract_id.as_str() == super::super::wav_artifact_back::HOST_CALL
        && operation.maximum_in_flight == 1
        && operation
            .target_kind
            .as_ref()
            .is_some_and(|kind| kind.as_str() == conduit_audio::AUDIO_PCM_INFO_ID)
        && operation.binding.maximum_input_bytes
            == conduit_semantic_catalog::AUDIO_PLAY_ALSA_PCM_BLOCK_BYTES
        && operation.binding.maximum_output_bytes == 0
}

impl BodyKernel<'_> {
    pub(crate) fn prepare_wav_artifacts(
        &mut self,
        plots: &[BodyPlotPlan],
        play: &BodyPlayIdentity,
        selected: Option<&WavArtifactSelection>,
    ) -> Result<(), String> {
        let placements = plots
            .iter()
            .flat_map(|plot| &plot.plan.fragments)
            .flat_map(|fragment| fragment.placements.iter().map(move |gear| (fragment, gear)))
            .filter(|(_, gear)| {
                gear.implementation_id.as_str()
                    == conduit_std_offers::AUDIO_WAV_ARTIFACT_IMPLEMENTATION
            });
        for (fragment, gear) in placements {
            let node = self
                .partitions
                .iter()
                .find(|part| {
                    part.plan_id == fragment.plan_id && part.fragment_id == fragment.fragment_id
                })
                .and_then(|part| part.node_for_placement(&gear.placement_id))
                .ok_or("Body WAV artifact placement was not lowered")?;
            if !matches!(
                self.scheduler.drivers().get(usize::from(node.0)),
                Some(InstalledBack::WavArtifact(_))
            ) {
                return Err("Body WAV artifact has no matching installed Back".into());
            }
            let session = super::super::wav_artifact_back::prepare_session(
                &play.plan_id,
                &play.active_play_id,
                gear,
                selected,
            )?;
            self.wav_artifacts.push((node, session));
        }
        Ok(())
    }
}

pub(super) fn complete(
    operation: &LoweredHostCall,
    request: HostCallRequest,
    scheduler: &mut InstalledScheduler,
    artifacts: &mut [(NodeId, WavArtifactSession)],
) -> Result<(), String> {
    if operation.node != request.node
        || operation.call != request.call
        || request.input.admitted_bytes != operation.binding.maximum_input_bytes
    {
        return Err("Body WAV request differs from its planned operation".into());
    }
    let session = artifacts
        .iter_mut()
        .find(|(node, _)| *node == request.node)
        .map(|(_, session)| session)
        .ok_or("Body WAV request has no selected artifact destination")?;
    let input = scheduler
        .host_value(request.input.value)
        .map_err(|error| format!("Body WAV input: {error:?}"))?;
    let outcome = super::super::wav_artifact_back::execute(session, input);
    scheduler
        .complete_host_call(request.node, request.request, outcome)
        .map_err(|error| format!("Body WAV completion: {error:?}"))?;
    Ok(())
}
