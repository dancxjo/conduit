//! Stage one microphone from checked metadata before the IMAGE ledger binds.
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
    pub fn from_selected_timer_and_microphone_image(
        config: StdHostConfig,
        image: &HostImage,
        catalog: &MakeCatalog,
        checked: &CheckedHostConfiguration,
    ) -> Result<Self, String> {
        Self::from_selected_speech_input_image(config, image, catalog, checked, None, None)
    }

    pub fn from_selected_speech_input_image(
        config: StdHostConfig,
        image: &HostImage,
        catalog: &MakeCatalog,
        checked: &CheckedHostConfiguration,
        recognizer: Option<crate::hosted_speech_recognition::WhisperSpeechAdapter>,
        speaker: Option<&crate::hosted_audio::HostedPlaybackSelection>,
    ) -> Result<Self, String> {
        Self::from_selected_speech_input_image_for_body(
            config, image, catalog, checked, recognizer, speaker, None,
        )
    }

    pub fn from_selected_speech_input_image_for_body(
        config: StdHostConfig,
        image: &HostImage,
        catalog: &MakeCatalog,
        checked: &CheckedHostConfiguration,
        recognizer: Option<crate::hosted_speech_recognition::WhisperSpeechAdapter>,
        speaker: Option<&crate::hosted_audio::HostedPlaybackSelection>,
        body: Option<&conduit_body::BodyId>,
    ) -> Result<Self, String> {
        bounded_image_preflight(&config, image)?;
        let memory = StagedImageMemory::verified(&config, image, checked, catalog)?;
        let playback = speaker
            .map(|selected| {
                prepare_playback_on(&config, image, catalog, checked, selected, &memory)
            })
            .transpose()?;
        let mut initial = InitialBases {
            playback,
            ..InitialBases::default()
        };
        initial.stage_speech(&config, image, catalog, checked, &memory, recognizer, body)?;
        initial.memory = Some(memory);
        Self::from_selected_initial_bases(config.clone(), image, catalog, initial)
    }
}

impl InitialBases<'_> {
    pub(crate) fn stage_speech(
        &mut self,
        config: &StdHostConfig,
        image: &HostImage,
        catalog: &MakeCatalog,
        checked: &CheckedHostConfiguration,
        memory: &StagedImageMemory<'_>,
        recognizer: Option<crate::hosted_speech_recognition::WhisperSpeechAdapter>,
        body: Option<&conduit_body::BodyId>,
    ) -> Result<(), String> {
        let conversation_context = if image
            .manifest
            .implementations
            .iter()
            .any(|id| id == conduit_std_offers::BODY_CONVERSATION_CONTEXT_STD_IMPLEMENTATION)
        {
            let body =
                body.ok_or("selected conversation context requires a retained Body owner")?;
            Some(crate::BodyConversationContextSource::pending_in_image(
                body, memory,
            )?)
        } else {
            None
        };
        let microphone =
            InitialMicrophone::stage_if_selected(config, image, catalog, checked, memory)?;
        let recognition = recognizer
            .map(|adapter| InitialWhisper::prepare(config, image, checked, adapter))
            .transpose()?;
        #[cfg(all(
            feature = "native-model-backing",
            target_arch = "x86_64",
            target_env = "gnu"
        ))]
        let ryan = super::ryan::InitialRyan::stage_if_selected(config, image, checked, memory)?;
        #[cfg(feature = "native-model-backing")]
        let ollama = super::ollama::InitialOllama::stage_if_selected(
            config, image, catalog, checked, memory,
        )?;
        self.conversation_context = conversation_context;
        self.microphone = microphone;
        self.recognition = recognition;
        #[cfg(all(
            feature = "native-model-backing",
            target_arch = "x86_64",
            target_env = "gnu"
        ))]
        {
            self.ryan = ryan;
        }
        #[cfg(feature = "native-model-backing")]
        {
            self.ollama = ollama;
        }
        Ok(())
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
        if !image
            .manifest
            .base_selections
            .iter()
            .any(|base| base.kind == BASE_KIND)
        {
            return Ok(None);
        }
        Self::prepare(config, image, catalog, checked, memory).map(Some)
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
        let format = match base.driver.as_str() {
            MICROPHONE_CLIP_IMPLEMENTATION => AlsaMicrophoneFormat::ExactHardware,
            CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION => AlsaMicrophoneFormat::AlsaPlug,
            _ => return Err("selected microphone Base has no ALSA implementation".into()),
        };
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
        let pcm_bytes = u64::from(duration)
            * u64::from(crate::hosted_microphone::SAMPLE_RATE_HZ)
            * u64::from(crate::hosted_microphone::CHANNELS)
            * u64::from(crate::hosted_microphone::BYTES_PER_SAMPLE)
            / 1000;
        let pool_id =
            format!("std/audio/alsa-input/{base_identity}/card-{card_id}/device-{device}");
        let mut budgets = image.manifest.resource_budgets.iter().filter(|budget| {
            budget.id == pool_id || budget.class == MICROPHONE_CAPTURE_RESOURCE_CLASS
        });
        let pool = budgets
            .next()
            .filter(|_| budgets.next().is_none())
            .ok_or("selected IMAGE requires one microphone resource budget")?;
        if pool.id != pool_id
            || pool.class != MICROPHONE_CAPTURE_RESOURCE_CLASS
            || pool.slots != 1
            || pcm_bytes > pool.bytes
        {
            return Err(
                "selected microphone budget differs from the exact device or finite clip".into(),
            );
        }

        let backing =
            memory.reserve(METADATA_BACKING_BYTES + ImageMemoryLease::owned_backing_bytes())?;
        let discovery = AlsaMicrophoneDiscovery::inspect_reviewed(
            text("executable")?,
            text("executable_sha256")?,
        )
        .map_err(|error| error.to_string())?;
        let mut matches = discovery.observations.iter().filter(|endpoint| {
            endpoint.card_id == card_id
                && endpoint.device == device
                && endpoint.base_identity == base_identity
        });
        let endpoint = matches
            .next()
            .filter(|_| matches.next().is_none())
            .cloned()
            .ok_or("reviewed microphone does not identify one actual ALSA endpoint")?;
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
        adapter.retain_image_backing(backing);
        let selected = |offer: &CapabilityOffer| {
            image.manifest.implementations.iter().any(|implementation| {
                implementation == offer.implementation.implementation_id.as_str()
            })
        };
        let mut capabilities: Vec<_> = [adapter.offer()].into_iter().filter(selected).collect();
        if format == AlsaMicrophoneFormat::AlsaPlug {
            capabilities.extend(
                [
                    conduit_std_offers::standing_microphone_pcm_offer(),
                    conduit_std_offers::stoppable_microphone_pcm_offer(),
                ]
                .into_iter()
                .filter(selected),
            );
        }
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

#[cfg(test)]
#[path = "microphone/tests.rs"]
mod tests;

#[cfg(all(test, target_arch = "x86_64"))]
#[path = "microphone/conversation_test.rs"]
mod conversation_test;
