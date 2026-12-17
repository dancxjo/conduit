//! Read the selected speaker realization and its current resource observation.
use crate::StdHost;
use conduit_core::{RealizationAdvertisement, ResourceObservation, SignId};

impl StdHost {
    pub fn selected_observed_reply_evidence(
        &self,
    ) -> Result<(RealizationAdvertisement, ResourceObservation), String> {
        let (realization, observation) = self.selected_playback_evidence()?;
        let selected = self.playback.as_ref().expect("current selected playback");
        if selected.uses_bounded_speech_queue()
            || !self.advertisement().capabilities.iter().any(|offer| {
                offer.implementation.implementation_id.as_str()
                    == conduit_std_offers::AUDIO_OBSERVED_REPLY_PLAY_IMPLEMENTATION
            })
        {
            return Err("the current Host has no selected observed reply playback Back".into());
        }
        Ok((selected.observed_reply_realization(realization.host_id), observation))
    }

    pub fn selected_playback_evidence(
        &self,
    ) -> Result<(RealizationAdvertisement, ResourceObservation), String> {
        let host = self.advertisement();
        let selected = self
            .playback
            .as_ref()
            .ok_or("no selected playback resource")?;
        if selected.boot_id != host.boot_id || selected.offer_generation != host.offer_generation {
            return Err("selected playback belongs to another Host incarnation".into());
        }
        let pool = selected.pool_id();
        let mut offers = host.resources.iter().filter(|offer| {
            offer.pool_id == pool
                && offer.class_id.as_str() == conduit_std_offers::AUDIO_PLAYBACK_RESOURCE_CLASS
        });
        let offer = offers
            .next()
            .filter(|_| offers.next().is_none())
            .ok_or("selected playback has no exact current resource offer")?;
        let sign = SignId::from(format!(
            "{}/playback-resource/{}",
            host.boot_id.as_str(),
            host.offer_generation.0,
        ));
        let [observation]: [ResourceObservation; 1] = self
            .kernel_resources
            .observe_offers(host, std::slice::from_ref(offer), &[sign])?
            .try_into()
            .map_err(|_| "selected playback observation count changed")?;
        Ok((
            selected.realization_advertisement(host.host_id.clone()),
            observation,
        ))
    }
}
