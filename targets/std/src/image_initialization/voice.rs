//! Consume the selected voice and writer before binding an IMAGE offer.
use super::*;
use crate::{
    hosted_speech_synthesis::EspeakSpeechAdapter, hosted_wav_artifact::WavArtifactSelection,
};
use conduit_std_offers::{
    AUDIO_WAV_ARTIFACT_RESOURCE_CLASS, RYAN_REPLY_STREAM_IMPLEMENTATION,
    RYAN_STREAM_IMPLEMENTATION, SPEECH_SYNTHESIZER_BASE, SPOKEN_ARTIFACT_IMPLEMENTATION,
    WAV_ARTIFACT_BASE, WAV_ARTIFACT_DRIVER,
};
use sha2::{Digest, Sha256};

pub(crate) struct InitialVoice {
    pub(super) entries: [BaseProviderEntry; 2],
    pub(super) adapter: EspeakSpeechAdapter,
    pub(super) artifact: WavArtifactSelection,
}

impl StdHost {
    pub fn from_selected_timer_and_artifact_voice_image(
        config: StdHostConfig,
        image: &HostImage,
        catalog: &MakeCatalog,
        checked: &conduit_host_make::CheckedHostConfiguration,
        adapter: EspeakSpeechAdapter,
        artifact: WavArtifactSelection,
    ) -> Result<Self, String> {
        Self::from_selected_artifact_voice_and_audio_image(
            config, image, catalog, checked, adapter, artifact, None,
        )
    }

    /// Prepare the exact voice, artifact writer, and any selected audio
    /// equipment against one checked IMAGE before advertising their Backs.
    pub fn from_selected_artifact_voice_and_audio_image(
        config: StdHostConfig,
        image: &HostImage,
        catalog: &MakeCatalog,
        checked: &conduit_host_make::CheckedHostConfiguration,
        adapter: EspeakSpeechAdapter,
        artifact: WavArtifactSelection,
        speaker: Option<&crate::hosted_audio::HostedPlaybackSelection>,
    ) -> Result<Self, String> {
        use super::finite_microphone::{InitialMicrophone, BASE_KIND as MICROPHONE_BASE};
        bounded_image_preflight(&config, image)?;
        let memory = crate::kernel_preparation::StagedImageMemory::verified(
            &config, image, checked, catalog,
        )?;
        let selects = |kind: &str| {
            checked
                .configuration()
                .bases
                .iter()
                .any(|base| base.kind == kind)
        };
        if selects("audio/speaker") != speaker.is_some() {
            return Err("checked voice IMAGE and selected speaker scope differ".into());
        }
        let voice = InitialVoice::prepare(&config, image, checked, adapter, artifact)?;
        let microphone = selects(MICROPHONE_BASE)
            .then(|| InitialMicrophone::prepare(&config, image, catalog, checked, &memory))
            .transpose()?;
        let playback = speaker
            .map(|selection| {
                prepare_playback_on(&config, image, catalog, checked, selection, &memory)
            })
            .transpose()?;
        Self::from_selected_initial_bases(
            config.clone(),
            image,
            catalog,
            InitialBases {
                voice: Some(voice),
                microphone,
                playback,
                memory: Some(memory),
                ..InitialBases::default()
            },
        )
    }
}

impl InitialVoice {
    pub(crate) fn prepare(
        config: &StdHostConfig,
        image: &HostImage,
        checked: &conduit_host_make::CheckedHostConfiguration,
        adapter: EspeakSpeechAdapter,
        artifact: WavArtifactSelection,
    ) -> Result<Self, String> {
        adapter
            .validate_host(&config.host_id, &config.boot_id, config.offer_generation)
            .map_err(|error| error.to_string())?;
        if !adapter.is_ryan()
            || artifact.boot_id != config.boot_id
            || artifact.offer_generation != config.offer_generation
        {
            return Err("initialized artifact voice differs from the selected Host Boot".into());
        }
        let manifest = &image.manifest;
        let has_implementation =
            |id: &str| manifest.implementations.iter().any(|entry| entry == id);
        let voice_offer = adapter.streaming_offer();
        let artifact_offer = conduit_std_offers::spoken_mask_offers()
            .into_iter()
            .find(|offer| {
                offer.implementation.implementation_id.as_str() == SPOKEN_ARTIFACT_IMPLEMENTATION
            })
            .ok_or("missing ordinary spoken artifact Back")?;
        let selects_stream = has_implementation(RYAN_STREAM_IMPLEMENTATION);
        let selects_replies = has_implementation(RYAN_REPLY_STREAM_IMPLEMENTATION);
        if !(selects_stream || selects_replies)
            || !has_implementation(SPOKEN_ARTIFACT_IMPLEMENTATION)
        {
            return Err("selected IMAGE must build its voice and WAV writer Backs".into());
        }
        let selected = checked
            .configuration()
            .bases
            .iter()
            .find(|base| base.kind == SPEECH_SYNTHESIZER_BASE)
            .and_then(|base| base.initialization.as_ref())
            .ok_or("checked streaming voice lacks its initialization")?;
        let field = |name| {
            selected
                .values
                .get(name)
                .and_then(serde_json::Value::as_str)
        };
        let coverage = voice_offer
            .realization_properties
            .first()
            .map(|property| format!("{:x}", Sha256::digest(property.canonical_value())));
        if field("provider_sha256") != Some(adapter.provider_sha256())
            || coverage.is_none()
            || field("language_coverage_sha256") != coverage.as_deref()
        {
            return Err(
                "initialized voice content or Language coverage differs from checked Source".into(),
            );
        }
        let selected_base = manifest
            .base_selections
            .iter()
            .find(|base| base.kind == SPEECH_SYNTHESIZER_BASE)
            .ok_or("checked streaming voice has no synthesizer Base")?;
        let mut adapter = adapter;
        adapter.bind_image_base(selected_base.id.as_str().into());
        let resource = adapter.resource_offer();
        let content_bytes = resource
            .content
            .as_ref()
            .ok_or("initialized voice lacks verified content")?
            .contract
            .maximum_bytes;
        let base = |kind: &str, driver: &str, capabilities, resource: ResourceOffer, bytes: u64| {
            let mut selected = manifest
                .base_selections
                .iter()
                .filter(|base| base.kind == kind);
            let (Some(selected), None) = (selected.next(), selected.next()) else {
                return Err("checked voice requires one exact realization of each Base");
            };
            if selected.driver != driver
                || !manifest.resource_budgets.iter().any(|budget| {
                    budget.id == resource.pool_id.as_str()
                        && budget.class == resource.class_id.as_str()
                        && budget.slots == resource.capacity_units
                        && budget.bytes >= bytes
                })
            {
                return Err("initialized voice resource differs from the selected IMAGE budget");
            }
            Ok(BaseProviderEntry {
                base_id: selected.id.as_str().into(),
                provider_instance_id: format!(
                    "{}/{}/{}",
                    config.host_id.as_str(),
                    config.boot_id.as_str(),
                    selected.id
                )
                .into(),
                provider_generation: config.offer_generation.0,
                implementation_id: driver.into(),
                mechanism_family: kind.into(),
                enforcement_class: BaseEnforcementClass::Cooperative,
                lifecycle: BaseLifecycle::Ready,
                capabilities,
                resources: vec![resource],
            })
        };
        let mut voice_capabilities = Vec::with_capacity(2);
        if selects_stream {
            voice_capabilities.push(voice_offer);
        }
        if selects_replies {
            voice_capabilities.push(
                adapter
                    .reply_streaming_offer()
                    .ok_or("selected reply Back requires Ryan")?,
            );
        }
        let voice = base(
            SPEECH_SYNTHESIZER_BASE,
            RYAN_STREAM_IMPLEMENTATION,
            voice_capabilities,
            resource,
            u64::from(content_bytes),
        )?;
        let writer = base(
            WAV_ARTIFACT_BASE,
            WAV_ARTIFACT_DRIVER,
            vec![artifact_offer],
            resource_offer(
                artifact.pool_id().as_str(),
                AUDIO_WAV_ARTIFACT_RESOURCE_CLASS,
                1,
            ),
            artifact.retention_bytes(),
        )?;
        Ok(Self {
            entries: [voice, writer],
            adapter,
            artifact,
        })
    }
}
