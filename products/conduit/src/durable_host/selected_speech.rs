//! Persistent, explicit local equipment selection before an installed Boot is
//! published or admitted into a Body. No provider is inferred at service start.
use crate::cli::InstalledSpeechOptions;
use conduit_plot::rust_binding::NativeRustBinding;
use conduit_std_host::{
    hosted_audio::{
        discover_alsa_playback, AlsaPlaybackObservation, ExplicitPlaybackAuthorization,
        HostedPlaybackSelection,
    },
    hosted_speech_synthesis::EspeakDiscovery,
    hosted_wav_artifact::WavArtifactSelection,
    StdHost,
};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

#[path = "selected_speech/retention.rs"]
mod retention;
use retention::RetentionSelection;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Selection {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    ryan: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    artifact_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    artifact_retention: Option<RetentionSelection>,
    card_id: String,
    device: u16,
    speaker_base_identity: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    speaker_executable_sha256: Option<String>,
    executable: PathBuf,
    data_root: PathBuf,
    voice: String,
    engine_dependencies: Vec<PathBuf>,
    provider_sha256: String,
    #[serde(default)]
    language_coverage: Option<Vec<u8>>,
}

pub(super) enum Change {
    Preserve,
    Replace(Box<Selection>),
    Remove,
}

#[derive(Clone)]
pub(crate) struct AttachedEquipment {
    pub(crate) playback: HostedPlaybackSelection,
    pub(crate) authorization: ExplicitPlaybackAuthorization,
    pub(crate) provider_sha256: String,
    pub(crate) realization_properties: Vec<conduit_core::StructuredConfigurationValue>,
    #[cfg(test)]
    pub(crate) before_play: Option<std::sync::Arc<std::sync::Barrier>>,
}

impl AttachedEquipment {
    pub(crate) fn advance_offer_generation(&mut self, host: &StdHost) -> Result<(), String> {
        let advertisement = host.advertisement();
        if self.playback.boot_id != advertisement.boot_id {
            return Err("selected speaker Boot changed during offer transition".into());
        }
        let prior = self.playback.offer_generation;
        self.playback.offer_generation = advertisement.offer_generation;
        if !self.matches(host) {
            self.playback.offer_generation = prior;
            return Err("selected speech equipment differs after offer transition".into());
        }
        Ok(())
    }

    pub(crate) fn matches(&self, host: &StdHost) -> bool {
        host.selected_spoken_equipment_matches(
            &self.playback,
            &self.provider_sha256,
            &self.realization_properties,
        )
    }
}

impl Selection {
    pub(super) fn uses_physical_speaker(&self) -> bool {
        !self.artifact_only
    }
    pub(super) fn validate(&self) -> Result<(), String> {
        self.validate_identity()?;
        self.coverage()?;
        Ok(())
    }

    /// Only explicit replacement/removal may supersede missing legacy coverage.
    /// Existing identity and any supplied declaration remain validated.
    pub(super) fn validate_for_reselection(&self) -> Result<(), String> {
        self.validate_identity()?;
        if self.language_coverage.is_some() {
            self.coverage()?;
        }
        Ok(())
    }

    fn validate_identity(&self) -> Result<(), String> {
        self.validate_inputs()?;
        if (!self.artifact_only && self.speaker_base_identity.is_empty())
            || self.speaker_base_identity.len() > 256
            || (self.ryan
                && !self.artifact_only
                && !self
                    .speaker_executable_sha256
                    .as_deref()
                    .is_some_and(is_sha256))
            || self.provider_sha256.len() != 64
            || !self
                .provider_sha256
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err("installed selected speech identity violates its finite bounds".into());
        }
        Ok(())
    }

    fn coverage(&self) -> Result<conduit_language::LanguageCoverage, String> {
        let bytes = self
            .language_coverage
            .as_ref()
            .ok_or("retained speech selection has no Language coverage; reselect equipment")?;
        if bytes.len() > conduit_core::MAXIMUM_REALIZATION_PROPERTY_BYTES {
            return Err("retained speech Language coverage exceeds its finite bound".into());
        }
        let coverage = conduit_language::LanguageCoverage::decode(bytes)
            .map_err(|error| format!("retained Language coverage: {error:?}"))?;
        conduit_language::validate_language_coverage(&coverage)
            .map_err(|error| format!("retained Language coverage: {error:?}"))?;
        let provider = if self.ryan { "ryan-onnx" } else { "espeak" };
        if coverage.evidence() != &format!("{provider}/provider/{}", self.provider_sha256) {
            return Err(
                "retained Language coverage differs from selected provider identity".into(),
            );
        }
        Ok(coverage)
    }

    fn validate_inputs(&self) -> Result<(), String> {
        if let Some(retention) = &self.artifact_retention {
            retention.limits()?;
        }
        if (!self.artifact_only && self.card_id.is_empty())
            || (self.artifact_only
                && (!self.card_id.is_empty()
                    || self.device != 0
                    || !self.speaker_base_identity.is_empty()))
            || self.card_id.len() > 128
            || self.voice.is_empty()
            || self.voice.len() > 64
            || !self
                .voice
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            || (self.ryan && !self.engine_dependencies.is_empty())
            || (!self.ryan && self.engine_dependencies.is_empty())
            || self.engine_dependencies.len() > 16
            || self.executable.as_os_str().is_empty()
            || self.data_root.as_os_str().is_empty()
            || self.executable.as_os_str().len() > 4096
            || self.data_root.as_os_str().len() > 4096
            || self
                .engine_dependencies
                .iter()
                .any(|path| path.as_os_str().is_empty() || path.as_os_str().len() > 4096)
        {
            return Err(
                "installed selected speech configuration violates its finite bounds".into(),
            );
        }
        Ok(())
    }

    fn discover(&self) -> Result<EspeakDiscovery, String> {
        let result = if self.ryan {
            EspeakDiscovery::inspect_ryan(&self.executable, &self.data_root)
        } else {
            EspeakDiscovery::inspect(
                &self.executable,
                &self.data_root,
                &self.voice,
                &self.engine_dependencies,
            )
        };
        result.map_err(|error| format!("configured speech provider refused: {error:?}"))
    }

    fn reviewed_with(
        mut self,
        speaker_base_identity: String,
        provider_sha256: String,
    ) -> Result<Self, String> {
        self.speaker_base_identity = speaker_base_identity;
        self.provider_sha256 = provider_sha256;
        self.validate()?;
        Ok(self)
    }

    /// Select the voice, optional speaker, and finite create-new WAV artifact pool
    /// before this Boot is advertised. Each Play gets its own exact name.
    /// Discovery does not open a PCM handle; the Back rechecks the device at Play.
    pub(super) fn attach_to_fresh_host_with_artifact(
        &self,
        host: &mut StdHost,
        artifact_root: &Path,
    ) -> Result<Option<AttachedEquipment>, String> {
        let offer = host.advertisement();
        let artifact = WavArtifactSelection::per_play_root_with_limits(
            artifact_root,
            offer.boot_id.clone(),
            offer.offer_generation,
            self.artifact_retention
                .as_ref()
                .map(RetentionSelection::limits)
                .transpose()?
                .unwrap_or(
                    conduit_std_host::hosted_wav_artifact::WavArtifactRetentionLimits::DEFAULT,
                ),
        )?;
        self.validate()?;
        let speaker_executable = self.speaker_executable_sha256.as_deref();
        if let Some(expected) = speaker_executable {
            verify_speaker_executable(expected)?;
        }
        let observation = if self.artifact_only {
            None
        } else {
            let observation = observe_speaker(&self.card_id, self.device)?;
            if observation.base_identity != self.speaker_base_identity {
                return Err(
                    "configured speaker observation identity changed; reselect equipment".into(),
                );
            }
            Some(observation)
        };
        if let Some(expected) = speaker_executable {
            verify_speaker_executable(expected)?;
        }
        let offered = host.advertisement().clone();
        let discovery = self.discover()?;
        let provider_sha256 = discovery.provider_sha256.clone();
        if provider_sha256 != self.provider_sha256 {
            return Err("configured speech provider content changed; reselect equipment".into());
        }
        let discovery = discovery
            .declare_language_coverage(self.coverage()?)
            .map_err(|error| format!("configured speech Language coverage: {error:?}"))?;
        let adapter = discovery
            .initialize(
                offered.host_id.clone(),
                offered.boot_id.clone(),
                offered.offer_generation,
                format!(
                    "grant/installed-speech-synthesis/{}",
                    offered.boot_id.as_str()
                )
                .into(),
                Duration::from_secs(30),
            )
            .map_err(|error| format!("initialize configured speech provider: {error:?}"))?;
        let realization_properties = adapter.offer().realization_properties;
        if self.artifact_only {
            host.attach_espeak_speech_and_wav_artifact(adapter, artifact)?;
            return Ok(None);
        }
        let observation = observation.ok_or("selected speaker observation is missing")?;
        let playback = HostedPlaybackSelection::from_observation(
            observation,
            offered.boot_id.clone(),
            offered.offer_generation,
        );
        let playback = if let Some(expected) = speaker_executable {
            playback.with_executable_sha256(expected.to_owned())?
        } else {
            playback.with_bounded_speech_queue()
        };
        host.attach_selected_playback(playback.clone())?;
        host.attach_espeak_speech_and_wav_artifact(adapter, artifact)?;
        Ok(Some(AttachedEquipment {
            playback,
            authorization: ExplicitPlaybackAuthorization::new(&format!(
                "grant/installed-selected-speech/{}",
                offered.boot_id.as_str()
            ))?,
            provider_sha256,
            realization_properties,
            #[cfg(test)]
            before_play: None,
        }))
    }
}

pub(super) fn change(options: InstalledSpeechOptions) -> Result<Change, String> {
    let artifact_retention = RetentionSelection::from_options(&options)?;
    let artifact_only = options.selected_artifact_speech || options.selected_ryan_artifact_speech;
    let ryan = options.selected_ryan_artifact_speech || options.selected_ryan_speech;
    let modes = [
        options.selected_speech,
        options.selected_artifact_speech,
        options.selected_ryan_artifact_speech,
        options.selected_ryan_speech,
        options.without_selected_speech,
    ];
    if modes.into_iter().filter(|mode| *mode).count() > 1
        || (artifact_only && (options.speaker_card.is_some() || options.speaker_device.is_some()))
        || (ryan && options.speech_voice.is_some())
    {
        return Err("select one explicit speech output mode".into());
    }
    if options.without_selected_speech {
        return Ok(Change::Remove);
    }
    if !options.selected_speech && !options.selected_ryan_speech && !artifact_only {
        return Ok(Change::Preserve);
    }
    let coverage = options
        .speech_language_coverage
        .as_deref()
        .map(conduit_std_host::hosted_speech_synthesis::read_language_coverage)
        .transpose()
        .map_err(|error| error.to_string())?;
    if coverage.is_none() && !options.selected_ryan_speech {
        return Err("selected speech needs Language coverage".into());
    }
    let mut selection = Selection {
        ryan,
        artifact_only,
        artifact_retention,
        card_id: if artifact_only {
            String::new()
        } else {
            options
                .speaker_card
                .ok_or("selected speech needs a speaker card")?
        },
        device: if artifact_only {
            0
        } else {
            options
                .speaker_device
                .ok_or("selected speech needs a speaker device")?
        },
        speaker_base_identity: String::new(),
        speaker_executable_sha256: if options.selected_ryan_speech {
            Some(speaker_executable_sha256()?)
        } else {
            None
        },
        executable: options
            .speech_executable
            .ok_or("selected speech needs an executable")?,
        data_root: options
            .speech_data
            .ok_or("selected speech needs voice data")?,
        voice: options
            .speech_voice
            .unwrap_or_else(|| if ryan { "en-US-ryan-medium" } else { "en-us" }.into()),
        engine_dependencies: options.speech_engine,
        provider_sha256: String::new(),
        language_coverage: None,
    };
    selection.validate_inputs()?;
    let speaker_identity = if artifact_only {
        String::new()
    } else {
        observe_speaker(&selection.card_id, selection.device)?.base_identity
    };
    if let Some(expected) = selection.speaker_executable_sha256.as_deref() {
        verify_speaker_executable(expected)?;
    }
    let discovery = selection.discover()?;
    let discovery = match coverage {
        Some(coverage) => discovery.declare_language_coverage(coverage),
        None => discovery.declare_ryan_english(),
    }
    .map_err(|error| format!("review selected speech Language coverage: {error:?}"))?;
    selection.language_coverage = Some(
        discovery
            .declared_language_coverage()
            .ok_or("speech provider has no reviewed Language coverage")?
            .clone()
            .encode()
            .map_err(|error| format!("encode selected Language coverage: {error:?}"))?,
    );
    Ok(Change::Replace(Box::new(selection.reviewed_with(
        speaker_identity,
        discovery.provider_sha256,
    )?)))
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn speaker_executable_sha256() -> Result<String, String> {
    let bytes = super::bounded_read(Path::new("/usr/bin/aplay"), 8 * 1024 * 1024)?;
    super::digest(&bytes)
        .strip_prefix("sha256:")
        .map(str::to_owned)
        .ok_or_else(|| "selected speaker executable has no SHA-256 identity".into())
}

fn verify_speaker_executable(expected: &str) -> Result<(), String> {
    if speaker_executable_sha256()? != expected {
        return Err("configured speaker executable changed; reselect equipment".into());
    }
    Ok(())
}

fn observe_speaker(card_id: &str, device: u16) -> Result<AlsaPlaybackObservation, String> {
    let observations = discover_alsa_playback()
        .map_err(|error| format!("discover configured speaker: {error}"))?;
    let mut matching = observations
        .into_iter()
        .filter(|item| item.card_id == card_id && item.device == device);
    let observation = matching
        .next()
        .ok_or("configured speaker is absent from current ALSA discovery")?;
    if matching.next().is_some() {
        return Err("configured speaker observation is ambiguous".into());
    }
    Ok(observation)
}

#[cfg(test)]
pub(super) fn fixture_retained_selection() -> Selection {
    Selection {
        ryan: false,
        artifact_only: false,
        artifact_retention: None,
        card_id: "missing-card".into(),
        device: 0,
        speaker_base_identity: "missing-card-identity".into(),
        speaker_executable_sha256: None,
        executable: "/missing/espeak-ng".into(),
        data_root: "/missing/espeak-ng-data".into(),
        voice: "en-us".into(),
        engine_dependencies: vec!["/missing/libespeak-ng.so".into()],
        provider_sha256: "a".repeat(64),
        language_coverage: Some(fixture_language_coverage(&"a".repeat(64))),
    }
}

#[cfg(test)]
pub(super) fn fixture_language_coverage(provider_sha256: &str) -> Vec<u8> {
    use conduit_language::{LanguageCoverage, LanguageId};
    use conduit_plot::rust_binding::BoundedSequence;
    LanguageCoverage::new(
        format!("espeak/provider/{provider_sha256}"),
        BoundedSequence::try_from_iter([LanguageId::new("language/english".into()).unwrap()])
            .unwrap(),
        BoundedSequence::try_from_iter([]).unwrap(),
        "selection-test@1".into(),
        BoundedSequence::try_from_iter([]).unwrap(),
        false,
    )
    .unwrap()
    .encode()
    .unwrap()
}

#[cfg(test)]
#[path = "selected_speech/tests.rs"]
mod tests;
