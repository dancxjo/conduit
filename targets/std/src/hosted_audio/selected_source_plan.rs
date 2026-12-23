//! Bind ordinary expanded Source to the Host's explicitly chosen speaker.
use super::ExplicitPlaybackAuthorization;
use crate::StdHost;
use conduit_core::{
    BaseImplementationId, Plan, SignId, MONOTONIC_MILLISECOND_TIMER_RESOURCE_CLASS,
};
use conduit_planner::{
    plan_expanded_canonical_with_selected_realizations, SelectedRealizationPlanning,
};
use conduit_plot::ExpandedCanonicalPlot;
use std::collections::BTreeMap;

impl StdHost {
    /// Select the current render clock and speaker for an already expanded Plot.
    /// The caller supplies its independently authorized playback grant identity.
    pub fn plan_expanded_with_selected_playback(
        &self,
        plot: &ExpandedCanonicalPlot,
        authorization: &ExplicitPlaybackAuthorization,
        request_sign: &SignId,
    ) -> Result<Plan, String> {
        if request_sign.as_str().is_empty() {
            return Err("playback planning requires an observation basis".into());
        }
        let selection = self
            .playback
            .as_ref()
            .ok_or("no selected playback resource")?;
        let advertisement = self.advertisement();
        let grant = self.playback_authority_grant(authorization.grant_id())?;
        let selected_pool = selection.pool_id();
        let pools = advertisement
            .resources
            .iter()
            .filter(|resource| {
                resource.pool_id == selected_pool
                    || resource.class_id.as_str() == MONOTONIC_MILLISECOND_TIMER_RESOURCE_CLASS
            })
            .cloned()
            .collect::<Vec<_>>();
        let signs = (0..pools.len())
            .map(|index| SignId::from(format!("{}/resource/{index}", request_sign.as_str())))
            .collect::<Vec<_>>();
        let observations = self
            .kernel_resources
            .observe_offers(advertisement, &pools, &signs)?;
        let realization = selection.realization_advertisement(advertisement.host_id.clone());
        plan_expanded_canonical_with_selected_realizations(
            plot,
            SelectedRealizationPlanning {
                hosts: std::slice::from_ref(advertisement),
                bases: &[BaseImplementationId::from("conduit.base/local@1")],
                requirements: &BTreeMap::new(),
                advertisements: &[realization],
                observations: &observations,
                policies: &BTreeMap::new(),
                connection_item_capacity: 1,
                connection_byte_capacity: conduit_semantic_catalog::AUDIO_PLAY_ALSA_PCM_BLOCK_BYTES,
                authority_grants: &[grant],
            },
        )
        .map_err(|error| error.to_string())
    }
}
