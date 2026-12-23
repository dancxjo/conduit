//! Offer bounded file playback independently of speech or a speaker.
use super::WavArtifactSelection;
use crate::StdHost;

impl StdHost {
    /// Equip an idle Host with one WAV destination. A Plan still needs
    /// a separate artifact-write grant for this Boot and offer generation.
    pub fn attach_wav_artifact(&mut self, selection: WavArtifactSelection) -> Result<(), String> {
        self.kernel_resources.require_reference_reconfiguration()?;
        if !self.kernel_resources.is_idle()
            || self.wav_artifact.is_some()
            || selection.boot_id != self.advertisement.boot_id
            || selection.offer_generation != self.advertisement.offer_generation
            || !selection.is_unpublished()
        {
            return Err("WAV destination is stale, unavailable or already attached".into());
        }
        let offer = conduit_std_offers::audio_write_wav_artifact_offer();
        let pool = selection.pool_id();
        if self
            .advertisement
            .capabilities
            .iter()
            .any(|item| item.capability_id == offer.capability_id)
            || self
                .advertisement
                .resources
                .iter()
                .any(|item| item.pool_id == pool)
        {
            return Err("WAV offer or resource already exists".into());
        }
        let mut advertisement = self.advertisement.clone();
        advertisement.resources.push(conduit_core::resource_offer(
            pool.as_str(),
            conduit_std_offers::AUDIO_WAV_ARTIFACT_RESOURCE_CLASS,
            1,
        ));
        advertisement.resources.sort();
        advertisement.capabilities.push(offer);
        crate::normalize_capability_offers(&mut advertisement.capabilities)?;
        let resources = self.kernel_resources.replacement_for(&advertisement)?;
        self.advertisement = advertisement;
        self.kernel_resources = resources;
        self.wav_artifact = Some(selection);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn standalone_artifact_refuses_stale_duplicate_and_existing_destinations() {
        let root = tempfile::tempdir().unwrap();
        let mut host = StdHost::new();
        let before = host.advertisement().clone();
        let path = root.path().join("instrument.wav");
        let selection =
            WavArtifactSelection::new(&path, before.boot_id.clone(), before.offer_generation)
                .unwrap();
        let mut stale = selection.clone();
        stale.boot_id = conduit_core::BootId::from("other-boot");
        assert!(host.attach_wav_artifact(stale).is_err());
        std::fs::write(&path, b"existing").unwrap();
        assert!(host.attach_wav_artifact(selection.clone()).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"existing");
        assert_eq!(host.advertisement(), &before);
        assert!(host.wav_artifact_authority_grant("grant/wav").is_err());
        std::fs::remove_file(&path).unwrap();
        host.attach_wav_artifact(selection.clone()).unwrap();
        let equipped = host.advertisement().clone();
        assert_eq!(equipped.capabilities.len(), before.capabilities.len() + 1);
        assert!(host.attach_wav_artifact(selection).is_err());
        assert_eq!(host.advertisement(), &equipped);
        assert!(!path.exists());
    }
}
