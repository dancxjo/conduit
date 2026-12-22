//! Attach exact selected playback sessions to resident Body placements.
use super::*;
use crate::hosted_audio::HostedPlaybackSelection;
pub(super) use crate::installed_std::playback_host::{complete, retire, supports, Sessions};

impl BodyKernel<'_> {
    pub(crate) fn prepare_playback(
        &mut self,
        plots: &[BodyPlotPlan],
        selected: Option<&HostedPlaybackSelection>,
    ) -> Result<(), String> {
        let placements = plots
            .iter()
            .flat_map(|plot| &plot.plan.fragments)
            .flat_map(|fragment| fragment.placements.iter().map(move |gear| (fragment, gear)))
            .filter(|(_, gear)| {
                gear.implementation_id.as_str()
                    == conduit_std_offers::AUDIO_PLAY_ALSA_HW_IMPLEMENTATION
            });
        for (fragment, gear) in placements {
            let node = self
                .partitions
                .iter()
                .find(|part| {
                    part.plan_id == fragment.plan_id && part.fragment_id == fragment.fragment_id
                })
                .and_then(|part| part.node_for_placement(&gear.placement_id))
                .ok_or("Body playback placement was not lowered")?;
            if !matches!(
                self.scheduler.drivers().get(usize::from(node.0)),
                Some(InstalledBack::AudioPlay(_))
            ) {
                return Err("Body playback has no matching installed Back".into());
            }
            let session = super::super::audio_play_back::prepare_session(gear, selected)?;
            self.playback_sessions.push((node, session));
        }
        Ok(())
    }
}
