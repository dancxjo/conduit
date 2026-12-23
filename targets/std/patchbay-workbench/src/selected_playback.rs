//! Opt-in Patchbay execution on an already initialized, authorized Host.
use super::*;
use conduit_core::SignId;
use conduit_std_host::hosted_audio::ExplicitPlaybackAuthorization;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Mutex,
};

pub struct SelectedPlaybackPatchbayAdapter {
    host: Mutex<StdHost>,
    authorization: ExplicitPlaybackAuthorization,
    observation_sequence: AtomicU64,
}

impl SelectedPlaybackPatchbayAdapter {
    /// Take custody of the exact Host whose speaker was explicitly selected.
    pub fn new(
        host: StdHost,
        authorization: ExplicitPlaybackAuthorization,
    ) -> Result<Self, String> {
        host.playback_authority_grant(authorization.grant_id())?;
        Ok(Self {
            host: Mutex::new(host),
            authorization,
            observation_sequence: AtomicU64::new(0),
        })
    }

    fn lock_host(&self) -> Result<std::sync::MutexGuard<'_, StdHost>, String> {
        self.host
            .lock()
            .map_err(|_| "selected Patchbay Host is unavailable".into())
    }
}

impl PatchbayHostAdapter for SelectedPlaybackPatchbayAdapter {
    fn advertisement(
        &self,
        host_id: HostId,
        boot_id: BootId,
        offer_generation: OfferGeneration,
        profile: PatchbayHostProfile,
    ) -> Result<HostAdvertisement, String> {
        let host = self.lock_host()?;
        let advertisement = host.advertisement();
        if !matches!(
            profile,
            PatchbayHostProfile::Authoring | PatchbayHostProfile::Reference
        ) || advertisement.host_id != host_id
            || advertisement.boot_id != boot_id
            || advertisement.offer_generation != offer_generation
        {
            return Err(
                "requested Patchbay surface differs from the selected playback Host".into(),
            );
        }
        Ok(advertisement.clone())
    }

    fn plan_expanded_local(
        &self,
        advertisement: &HostAdvertisement,
        expanded: &conduit_plot::ExpandedCanonicalPlot,
    ) -> Result<Plan, String> {
        let host = self.lock_host()?;
        if host.advertisement() != advertisement {
            return Err("Patchbay planning advertisement is stale".into());
        }
        if !expanded
            .gears
            .iter()
            .any(|gear| gear.kind_id.as_str() == "audio/play")
        {
            return host
                .plan_expanded_local(expanded)
                .map_err(|error| error.to_string());
        }
        let sequence = self
            .observation_sequence
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
                value.checked_add(1)
            })
            .map_err(|_| "Patchbay playback observation sequence is exhausted")?;
        let basis = SignId::from(format!(
            "patchbay/{}/{}/playback/{sequence}",
            advertisement.host_id.as_str(),
            advertisement.boot_id.as_str(),
        ));
        host.plan_expanded_with_selected_playback(expanded, &self.authorization, &basis)
    }

    fn run_fragment(
        &self,
        advertisement: &HostAdvertisement,
        fragment: PlanFragment,
    ) -> Result<PatchbayHostExecution, String> {
        let mut host = self.lock_host()?;
        if host.advertisement() != advertisement {
            return Err("Patchbay playback advertisement is stale".into());
        }
        run_host_fragment(&mut host, fragment)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_std_host::hosted_audio::{AlsaPlaybackObservation, HostedPlaybackSelection};

    #[test]
    fn selected_dsp_playback_adapter_retains_exact_boot_authority_scope() {
        let config = StdHostConfig {
            host_id: "patchbay-selected/host".into(),
            boot_id: "patchbay-selected/boot".into(),
            offer_generation: OfferGeneration(4),
        };
        let authorization =
            ExplicitPlaybackAuthorization::new("grant/patchbay-test-speaker").unwrap();
        let unselected = StdHost::new_with_composition(
            config.clone(),
            StdHostComposition::minimal().with_time(),
        );
        assert!(SelectedPlaybackPatchbayAdapter::new(unselected, authorization.clone()).is_err());

        let selected = HostedPlaybackSelection::from_observation(
            AlsaPlaybackObservation {
                card_index: 0,
                card_id: "TEST".into(),
                card_name: "Fixture card".into(),
                device: 0,
                device_name: "Fixture output".into(),
                base_identity: "patchbay-test-audio".into(),
            },
            config.boot_id.clone(),
            config.offer_generation,
        );
        let host = StdHost::new_with_playback(
            config.clone(),
            StdHostComposition::minimal().with_time(),
            selected,
        )
        .unwrap();
        let adapter = SelectedPlaybackPatchbayAdapter::new(host, authorization).unwrap();
        let advertisement = adapter
            .advertisement(
                config.host_id.clone(),
                config.boot_id,
                config.offer_generation,
                PatchbayHostProfile::Authoring,
            )
            .unwrap();
        assert!(advertisement
            .capabilities
            .iter()
            .any(|offer| offer.kind_id.as_str() == "audio/play"));
        assert!(adapter
            .advertisement(
                config.host_id,
                "patchbay-selected/stale-boot".into(),
                config.offer_generation,
                PatchbayHostProfile::Authoring,
            )
            .is_err());
    }
}
