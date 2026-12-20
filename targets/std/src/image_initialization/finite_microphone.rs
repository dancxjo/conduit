//! Initialize only the exact microphone provider selected by a checked IMAGE.
use super::*;
use crate::{
    hosted_microphone::{
        AlsaMicrophoneAdapter, AlsaMicrophoneDiscovery, AlsaMicrophoneFormat, MicrophoneLimits,
    },
    kernel_preparation::{ImageMemoryLease, StagedImageMemory},
};
use conduit_host_make::{CheckedHostConfiguration, ConfigurationValue};
use conduit_std_offers::{
    CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION, MICROPHONE_CAPTURE_RESOURCE_CLASS,
    MICROPHONE_CLIP_IMPLEMENTATION,
};
use std::time::Duration;

const BASE_KIND: &str = "audio/microphone";
const METADATA_BACKING_BYTES: usize = 2 * 1024 * 1024;

pub(crate) struct InitialMicrophone {
    pub(super) entry: BaseProviderEntry,
    pub(super) adapter: AlsaMicrophoneAdapter,
}

impl StdHost {
    /// Stage the selected finite capture provider without opening a PCM stream.
    pub fn from_selected_timer_and_finite_microphone_image(
        config: StdHostConfig,
        image: &HostImage,
        catalog: &MakeCatalog,
        checked: &CheckedHostConfiguration,
        speaker: Option<&crate::hosted_audio::HostedPlaybackSelection>,
    ) -> Result<Self, String> {
        if !checked
            .configuration()
            .bases
            .iter()
            .any(|base| base.kind == BASE_KIND)
        {
            return Err("selected IMAGE requires a microphone Base".into());
        }
        Self::from_selected_timer_and_audio_image(config, image, catalog, checked, speaker)
    }

    /// Stage each checked audio provider without opening or starting audio.
    pub fn from_selected_timer_and_audio_image(
        config: StdHostConfig,
        image: &HostImage,
        catalog: &MakeCatalog,
        checked: &CheckedHostConfiguration,
        speaker: Option<&crate::hosted_audio::HostedPlaybackSelection>,
    ) -> Result<Self, String> {
        bounded_image_preflight(&config, image)?;
        let memory = StagedImageMemory::verified(&config, image, checked, catalog)?;
        let has_base = |kind: &str| {
            checked
                .configuration()
                .bases
                .iter()
                .any(|base| base.kind == kind)
        };
        let microphone =
            InitialMicrophone::stage_if_selected(&config, image, catalog, checked, &memory)?;
        let playback = speaker
            .map(|selection| {
                prepare_playback_on(&config, image, catalog, checked, selection, &memory)
            })
            .transpose()?;
        let ryan = if has_base(conduit_std_offers::RYAN_SYNTHESIZER_BASE_KIND) {
            Some(super::initial_bases::ryan::InitialRyan::prepare(
                &config, image, catalog, checked, &memory,
            )?)
        } else {
            None
        };
        #[cfg(target_os = "linux")]
        let ollama = super::ollama::InitialOllama::stage_if_selected(
            &config, image, catalog, checked, &memory,
        )?;
        Self::from_selected_initial_bases(
            config.clone(),
            image,
            catalog,
            InitialBases {
                microphone,
                ryan,
                #[cfg(target_os = "linux")]
                ollama,
                playback,
                memory: Some(memory),
                ..InitialBases::default()
            },
        )
    }
}

impl InitialMicrophone {
    pub(crate) fn stage_if_selected(
        config: &StdHostConfig,
        image: &HostImage,
        catalog: &MakeCatalog,
        checked: &CheckedHostConfiguration,
        memory: &StagedImageMemory<'_>,
    ) -> Result<Option<Self>, String> {
        checked
            .configuration()
            .bases
            .iter()
            .any(|base| base.kind == BASE_KIND)
            .then(|| Self::prepare(config, image, catalog, checked, memory))
            .transpose()
    }

    fn prepare(
        config: &StdHostConfig,
        image: &HostImage,
        catalog: &MakeCatalog,
        checked: &CheckedHostConfiguration,
        memory: &StagedImageMemory<'_>,
    ) -> Result<Self, String> {
        let mut bases = image
            .manifest
            .base_selections
            .iter()
            .filter(|base| base.kind == BASE_KIND);
        let base = bases
            .next()
            .filter(|_| bases.next().is_none())
            .ok_or("selected IMAGE requires one microphone Base")?;
        let (format, offer) = match base.driver.as_str() {
            MICROPHONE_CLIP_IMPLEMENTATION => (
                AlsaMicrophoneFormat::ExactHardware,
                conduit_std_offers::finite_microphone_pcm_offer(),
            ),
            CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION => (
                AlsaMicrophoneFormat::AlsaPlug,
                conduit_std_offers::converted_finite_microphone_pcm_offer(),
            ),
            _ => return Err("selected microphone Base has no reviewed ALSA implementation".into()),
        };
        let standing = conduit_std_offers::stoppable_microphone_pcm_offer();
        let selected = |offer: &conduit_core::CapabilityOffer| {
            image.manifest.implementations.iter().any(|implementation| {
                implementation == offer.implementation.implementation_id.as_str()
            })
        };
        let mut capabilities = Vec::new();
        if selected(&offer) {
            capabilities.push(offer);
        }
        if selected(&standing) {
            if format != AlsaMicrophoneFormat::AlsaPlug {
                return Err("standing microphone requires the selected ALSA plug Base".into());
            }
            capabilities.push(standing);
        }
        if capabilities.is_empty() {
            return Err("IMAGE did not select a matching microphone PCM Back".into());
        }
        let contract = catalog
            .initialization_contracts
            .get(&base.driver)
            .ok_or("selected microphone initialization contract missing")?;
        let values = checked
            .configuration()
            .bases
            .iter()
            .find(|base| base.kind == BASE_KIND)
            .and_then(|base| base.initialization.as_ref())
            .ok_or("selected microphone initialization missing")?
            .checked_values(contract)?;
        let text = |key| match values.get(key) {
            Some(ConfigurationValue::Text(value)) => Ok(value.as_str()),
            _ => Err(format!("invalid microphone text field {key}")),
        };
        let number = |key| match values.get(key) {
            Some(ConfigurationValue::U64(value)) => Ok(*value),
            _ => Err(format!("invalid microphone count field {key}")),
        };
        let device = u16::try_from(number("device")?).map_err(|_| "invalid microphone device")?;
        let card_id = text("card_id")?;
        let base_identity = text("base_identity")?;
        let duration = u32::try_from(number("capture_milliseconds")?)
            .map_err(|_| "invalid microphone capture duration")?;
        let pool_id =
            format!("std/audio/alsa-input/{base_identity}/card-{card_id}/device-{device}");
        let mut budgets =
            image.manifest.resource_budgets.iter().filter(|pool| {
                pool.id == pool_id || pool.class == MICROPHONE_CAPTURE_RESOURCE_CLASS
            });
        let pool = budgets
            .next()
            .filter(|_| budgets.next().is_none())
            .ok_or("selected IMAGE requires one microphone resource budget")?;
        let pcm_bytes = u64::from(duration)
            * u64::from(crate::hosted_microphone::SAMPLE_RATE_HZ / 1000)
            * u64::from(crate::hosted_microphone::CHANNELS)
            * u64::from(crate::hosted_microphone::BYTES_PER_SAMPLE);
        if pool.id != pool_id
            || pool.class != MICROPHONE_CAPTURE_RESOURCE_CLASS
            || pool.slots != 1
            || pcm_bytes > pool.bytes
        {
            return Err(
                "microphone budget differs from the selected device or capture extent".into(),
            );
        }
        let lease =
            memory.reserve(METADATA_BACKING_BYTES + ImageMemoryLease::owned_backing_bytes())?;
        let discovery = AlsaMicrophoneDiscovery::inspect_reviewed(
            text("executable")?,
            text("executable_sha256")?,
        )
        .map_err(|error| error.to_string())?;
        let mut endpoints = discovery.observations.iter().filter(|endpoint| {
            endpoint.card_id == card_id
                && endpoint.device == device
                && endpoint.base_identity == base_identity
        });
        let endpoint = endpoints
            .next()
            .filter(|_| endpoints.next().is_none())
            .cloned()
            .ok_or("selected IMAGE does not identify one actual microphone")?;
        let mut adapter = discovery
            .initialize_with_format(
                &endpoint,
                MicrophoneLimits {
                    capture_milliseconds: duration,
                    timeout: Duration::from_millis(number("timeout_milliseconds")?),
                },
                format,
            )
            .map_err(|error| error.to_string())?;
        adapter.retain_image_metadata(lease);
        Ok(Self {
            entry: BaseProviderEntry {
                base_id: base.id.as_str().into(),
                provider_instance_id: format!("{pool_id}/{}", adapter.executable_sha256()).into(),
                provider_generation: config.offer_generation.0,
                implementation_id: base.driver.as_str().into(),
                mechanism_family: BASE_KIND.into(),
                enforcement_class: BaseEnforcementClass::Cooperative,
                lifecycle: BaseLifecycle::Ready,
                capabilities,
                resources: vec![resource_offer(
                    &pool_id,
                    MICROPHONE_CAPTURE_RESOURCE_CLASS,
                    1,
                )],
            },
            adapter,
        })
    }
}
