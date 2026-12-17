//! Retained checked Host initialization; declarations confer no runtime readiness.
use super::{
    bounded_read, installation_read, owner_lock, read_installation, running_target_id,
    write_json_atomic,
};
#[cfg(target_os = "linux")]
use conduit::creche;
use conduit_host_make::{
    canonical_host_configuration_conduit, check_host_configuration,
    parse_host_configuration_conduit, CheckedHostConfiguration,
};
use conduit_std_host::StdHost;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[path = "selected_host_configuration/ambient.rs"]
mod ambient;
#[cfg(target_os = "linux")]
#[path = "selected_host_configuration/environment_recording_history.rs"]
mod environment_recording_history;
#[path = "selected_host_configuration/image.rs"]
mod image;
#[path = "selected_host_configuration/microphone.rs"]
mod microphone;
#[path = "selected_host_configuration/playback.rs"]
mod playback;
#[path = "selected_host_configuration/regional.rs"]
mod regional;
#[cfg(target_os = "linux")]
#[path = "selected_host_configuration/snapshot_read.rs"]
mod snapshot_read;
pub(crate) use regional::viewer_preferences;
#[cfg(target_os = "linux")]
#[path = "selected_host_configuration/body_residence.rs"]
pub(crate) mod body_residence;
#[path = "selected_host_configuration/recognition.rs"]
mod recognition;
#[path = "selected_host_configuration/recording_producer.rs"]
mod recording_producer;
#[cfg(target_os = "linux")]
#[path = "selected_host_configuration/residence_configuration.rs"]
mod residence_configuration;
#[cfg(target_os = "linux")]
#[path = "selected_host_configuration/residence_transition.rs"]
mod residence_transition;
#[cfg(target_os = "linux")]
#[path = "selected_host_configuration/residence_workset.rs"]
mod residence_workset;
const MAXIMUM_SOURCE_BYTES: u64 = 16 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Selection {
    source: String,
    configuration_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    host_image: Option<conduit_host_make::HostImage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    residence_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    recording_producer: Option<recording_producer::Selection>,
}
impl Selection {
    pub(in crate::durable_host) fn has_residence_source(&self) -> bool {
        self.residence_source.is_some()
    }
    fn from_source(source: &str, target: &str) -> Result<Self, String> {
        let checked = check(source)?;
        require_target(&checked, target)?;
        let source = canonical_host_configuration_conduit(checked.configuration())
            .map_err(|e| format!("canonical Host configuration: {e:?}"))?;
        if source.len() as u64 > MAXIMUM_SOURCE_BYTES {
            return Err("canonical Host configuration exceeds retained bound".into());
        }
        Ok(Self {
            source,
            configuration_id: checked.configuration_id().into(),
            host_image: None,
            residence_source: None,
            recording_producer: None,
        })
    }
    pub(super) fn validate_speech_overlap(
        &self,
        speech: Option<&super::selected_speech::Selection>,
    ) -> Result<(), String> {
        let checked = self.checked()?;
        let bases = &checked.configuration().bases;
        let voice = bases.iter().find(|base| base.kind == conduit_std_offers::SPEECH_SYNTHESIZER_BASE);
        if let Some(voice) = voice {
            let provider = voice.initialization.as_ref()
                .and_then(|initialization| initialization.values.get("provider_sha256"))
                .and_then(serde_json::Value::as_str);
            if !speech.is_some_and(|selection| selection.matches_artifact_voice(provider)) {
                return Err("checked voice IMAGE differs from the retained Ryan artifact provider".into());
            }
        }
        if speech.is_some_and(|selection| selection.uses_physical_speaker())
            && bases.iter().any(|base| base.kind == "audio/speaker" && base.initialization.is_some())
        {
            return Err("checked speaker conflicts with retained physical speech selection; explicitly remove one selection".into());
        }
        Ok(())
    }
    pub(super) fn checked(&self) -> Result<CheckedHostConfiguration, String> {
        if self.recording_producer.is_some() && self.residence_source.is_none() {
            return Err("recording producer selection requires a residence Source".into());
        }
        let checked = if let Some(source) = &self.residence_source {
            #[cfg(not(target_os = "linux"))]
            {
                let _ = source;
                return Err("selected Body residence requires Linux".into());
            }
            #[cfg(target_os = "linux")]
            {
                let _ = source;
                self.checked_residence()?
            }
        } else if let Some(image) = &self.host_image {
            image::check_image(&self.source, image)?
        } else {
            check(&self.source)?
        };
        if self.host_image.is_none() && checked.configuration().bases.iter().any(|base| {
            matches!(base.kind.as_str(), conduit_std_offers::SPEECH_SYNTHESIZER_BASE | conduit_std_offers::WAV_ARTIFACT_BASE)
        }) {
            return Err("selected artifact voice requires its exact canonical --image".into());
        }
        if self.host_image.is_none() && ambient::selected(&checked) {
            return Err("selected Ambient source requires its exact canonical --image".into());
        }
        if self.host_image.is_none()
            && checked.configuration().bases.iter().any(|base| {
                base.initialization.is_some()
                    && matches!(
                        base.kind.as_str(),
                        conduit_std_offers::ENVIRONMENT_RECORDING_HISTORY_BASE
                            | conduit_std_offers::QUANTITY_OBSERVATION_FACE_BASE
                            | conduit_std_offers::REPORTED_GENERATION_FACE_BASE
                            | conduit_std_offers::REPORTED_GENERATION_PAIR_FACE_BASE
                            | conduit_std_offers::ENVIRONMENT_RECORDING_PAIR_HISTORY_BASE
                    )
            })
        {
            return Err(
                "selected recording or quantity projection requires its exact canonical --image"
                    .into(),
            );
        }
        if self.host_image.is_none()
            && checked.configuration().bases.iter().any(|base| {
                matches!(
                    base.kind.as_str(),
                    conduit_workspace_make::CPU_BASE_KIND
                        | conduit_workspace_make::CRECHE_ENCOUNTER_BASE_KIND
                        | conduit_std_offers::SOURCE_CHECK_BASE_KIND
                )
            })
        {
            return Err(
                "selected CPU, Crèche or compiler requires its exact canonical --image".into(),
            );
        }
        if self.host_image.is_none()
            && checked.resolved_bases().iter().any(|(_, driver)| {
                matches!(
                    driver.as_str(),
                    conduit_std_offers::WHISPER_WINDOWS_IMPLEMENTATION
                        | conduit_std_offers::WHISPER_VAD_WINDOWS_BASE_IMPLEMENTATION
                )
            })
        {
            return Err("selected Whisper windows require their exact canonical --image".into());
        }
        if checked.configuration_id() != self.configuration_id {
            return Err("retained Host configuration identity changed".into());
        }
        Ok(checked)
    }
    pub(super) fn validate(&self) -> Result<(), String> {
        self.checked().map(|_| ())
    }
    pub(super) fn attach_to_fresh_host(&self, host: &mut StdHost) -> Result<(), String> {
        let checked = self.checked()?;
        require_target(&checked, running_target_id()?)?;
        host.set_declared_name(
            conduit_core::HostDeclaredName::new(checked.configuration().name.clone())
                .map_err(|e| e.to_string())?,
        )?;
        let mut initialized = std::collections::BTreeSet::new();
        for base in &checked.configuration().bases {
            let Some(initialization) = &base.initialization else {
                continue;
            };
            if !initialized.insert(&base.kind) {
                continue;
            }
            match base.implementation.as_deref().or_else(|| {
                checked
                    .resolved_bases()
                    .iter()
                    .find(|(kind, _)| kind == &base.kind)
                    .map(|(_, implementation)| implementation.as_str())
            }) {
                Some(
                    implementation @ (conduit_std_offers::MICROPHONE_CLIP_IMPLEMENTATION
                    | conduit_std_offers::CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION),
                ) => {
                    let adapter = microphone::initialize(initialization, implementation)?;
                    host.attach_microphone(adapter)?;
                }
                // The local viewer initializes its regional Base when the terminal opens.
                Some(regional::IMPLEMENTATION) => {
                    regional::parameters(initialization).map(|_| ())?
                }
                Some(conduit_std_offers::AUDIO_PLAY_ALSA_HW_IMPLEMENTATION) => {
                    let selected = playback::initialize(initialization, host)?;
                    host.attach_selected_playback(selected)?;
                }
                #[cfg(not(all(target_os = "linux", feature = "native-display")))]
                Some("display/linear-framebuffer@1" | "hosted/native-visual-preferences@1") => {
                    return Err(
                        "selected scanout requires the native-display product feature".into(),
                    )
                }
                #[cfg(all(target_os = "linux", feature = "native-display"))]
                Some("display/linear-framebuffer@1" | "hosted/native-visual-preferences@1") => {
                    conduit_workspace_make::CheckedNativeMaskInitialization::from_configuration(
                        &checked,
                    )?;
                }
                Some(conduit_std_offers::WHISPER_CLIP_SPEECH_IMPLEMENTATION) => {
                    host.attach_whisper_clip_recognizer(recognition::initialize(initialization)?)?;
                }
                _ => return Err("checked Base has no installed initialization adapter".into()),
            }
        }
        Ok(())
    }
}
fn check(source: &str) -> Result<CheckedHostConfiguration, String> {
    if source.len() as u64 > MAXIMUM_SOURCE_BYTES {
        return Err("Host configuration exceeds retained bound".into());
    }
    let configuration = parse_host_configuration_conduit(source)
        .map_err(|e| format!("Host configuration decode: {e:?}"))?;
    let checked = check_host_configuration(
        configuration,
        &conduit_workspace_make::catalog(),
        &conduit_workspace_make::package_set(),
    )
    .map_err(|e| format!("Host configuration refused: {e:?}"))?;
    let source_modes = checked
        .configuration()
        .bases
        .iter()
        .filter(|base| {
            base.initialization.is_some()
                && matches!(
                    base.kind.as_str(),
                    conduit_std_offers::AMBIENT_HOME_SOURCE_BASE
                        | conduit_std_offers::ENVIRONMENT_RECORDING_HISTORY_BASE
                )
        })
        .count();
    if source_modes > 1 {
        return Err(
            "selected Host supports one exact Ambient or original-recording Source mode".into(),
        );
    }
    for base in &checked.configuration().bases {
        if let Some(initialization) = &base.initialization {
            let implementation = checked
                .resolved_bases()
                .iter()
                .find(|(kind, _)| kind == &base.kind)
                .map(|(_, implementation)| implementation.as_str());
            match implementation {
                Some(
                    implementation @ (conduit_std_offers::MICROPHONE_CLIP_IMPLEMENTATION
                    | conduit_std_offers::CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION),
                ) => microphone::validate(initialization, implementation)?,
                // The local viewer initializes its regional Base when the terminal opens.
                Some(regional::IMPLEMENTATION) => {
                    regional::parameters(initialization).map(|_| ())?
                }
                Some(
                    conduit_std_offers::AUDIO_PLAY_ALSA_HW_IMPLEMENTATION
                    | conduit_std_offers::AUDIO_SPEAKER_BOUNDED_SPEECH_BASE_IMPLEMENTATION,
                ) => playback::validate(initialization)?,
                #[cfg(not(all(target_os = "linux", feature = "native-display")))]
                Some("display/linear-framebuffer@1" | "hosted/native-visual-preferences@1") => {
                    return Err(
                        "selected scanout requires the native-display product feature".into(),
                    )
                }
                #[cfg(all(target_os = "linux", feature = "native-display"))]
                Some("display/linear-framebuffer@1" | "hosted/native-visual-preferences@1") => {
                    conduit_workspace_make::CheckedNativeMaskInitialization::from_configuration(
                        &checked,
                    )?;
                }
                Some(
                    conduit_std_offers::AMBIENT_HOME_SOURCE_IMPLEMENTATION
                    | conduit_std_offers::AMBIENT_CLOCK_SOURCE_IMPLEMENTATION
                    | conduit_std_offers::AMBIENT_WALLPAPER_SOURCE_IMPLEMENTATION,
                ) => {
                    conduit_std_host::ambient_home_observation::CheckedAmbientHomeSource::from_configuration(&checked)?;
                }
                Some(
                    conduit_std_offers::ENVIRONMENT_RECORDING_HISTORY_IMPLEMENTATION
                    | conduit_std_offers::ENVIRONMENT_RECORDING_PAIR_HISTORY_IMPLEMENTATION,
                ) => {
                    #[cfg(target_os = "linux")]
                    environment_recording_history::validate(&checked)?;
                    #[cfg(not(target_os = "linux"))]
                    return Err(
                        "environment recording directory initialization requires Linux".into(),
                    );
                }
                Some(
                    conduit_std_offers::QUANTITY_OBSERVATION_FACE_DRIVER
                    | conduit_std_offers::REPORTED_GENERATION_FACE_DRIVER
                    | conduit_std_offers::REPORTED_GENERATION_PAIR_FACE_DRIVER,
                ) => {
                    // The checked IMAGE initializer validates exact named pools.
                }
                Some(
                    conduit_std_offers::WHISPER_CLIP_SPEECH_IMPLEMENTATION
                    | conduit_std_offers::WHISPER_WINDOWS_IMPLEMENTATION
                    | conduit_std_offers::WHISPER_VAD_WINDOWS_BASE_IMPLEMENTATION,
                ) => {
                    recognition::validate(initialization)?;
                }
                Some(conduit_std_offers::OLLAMA_PROVIDER_IMPLEMENTATION) => {
                    // The ambient IMAGE initializer binds the observed offer and its pools.
                }
                Some(conduit_std_offers::RYAN_STREAM_IMPLEMENTATION) => {
                    for name in ["provider_sha256", "language_coverage_sha256"] {
                        if !initialization.values.get(name).and_then(serde_json::Value::as_str)
                            .is_some_and(|hash| hash.len() == 64 && hash.bytes().all(|byte| {
                                byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)
                            }))
                        {
                            return Err(format!("checked artifact voice requires canonical {name}"));
                        }
                    }
                }
                Some(conduit_workspace_make::CPU_IMPLEMENTATION) => {
                    conduit_workspace_make::CheckedCpuInitialization::from_configuration(&checked)?;
                }
                #[cfg(target_os = "linux")]
                Some(conduit_body_make::deployment_runtime_catalog::CRECHE_IMPLEMENTATION) => {
                    creche::validate(initialization)?;
                }
                Some(conduit_std_offers::SOURCE_CHECK_IMPLEMENTATION) => {
                    conduit_workspace_make::CheckedSourceCheckInitialization::from_configuration(
                        &checked,
                    )?;
                }
                _ => return Err("checked Base has no installed initialization adapter".into()),
            }
        }
    }
    Ok(checked)
}
fn require_target(checked: &CheckedHostConfiguration, target: &str) -> Result<(), String> {
    if checked.profile().target.key() != target {
        return Err("checked Host target differs from actual running board".into());
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn configure(
    state_dir: &Path,
    source: Option<&Path>,
    clear: bool,
) -> Result<(), String> {
    configure_with_image(state_dir, source, clear, None)
}
pub(super) fn configure_with_image(
    state_dir: &Path,
    source: Option<&Path>,
    clear: bool,
    image_path: Option<&Path>,
) -> Result<(), String> {
    configure_with_residence(state_dir, source, clear, image_path, None, None)
}
pub(super) fn configure_with_residence(
    state_dir: &Path,
    source: Option<&Path>,
    clear: bool,
    image_path: Option<&Path>,
    residence_path: Option<&Path>,
    recording_producer_path: Option<&Path>,
) -> Result<(), String> {
    if recording_producer_path.is_some() && residence_path.is_none() {
        return Err("recording producer selection requires a residence Source".into());
    }
    if source.is_some() == clear
        || (image_path.is_some() || residence_path.is_some()) && (clear || source.is_none())
    {
        return Err("select a Host configuration or explicitly clear it".into());
    }
    let _host = owner_lock::acquire(state_dir)?;
    let _body = owner_lock::body(state_dir)?;
    // A durable Owner journal may have published the new biography before its
    // matching installation binding. Recover that tuple under both locks before
    // any reader validates the old binding against the new biography.
    if state_dir
        .join("body/owner-transaction.json")
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        super::owner::recover_retained_state(state_dir)?;
    }
    let path = state_dir.join("installation.json");
    let mut installation = installation_read::read_for_configuration_change(&path)?;
    let selection = if let Some(path) = source {
        if !path
            .file_name()
            .and_then(|v| v.to_str())
            .is_some_and(|v| v.ends_with(".host.conduit"))
        {
            return Err("Host configuration requires canonical .host.conduit source".into());
        }
        let bytes = bounded_read(path, MAXIMUM_SOURCE_BYTES)?;
        let source = std::str::from_utf8(&bytes).map_err(|_| "Host configuration must be UTF-8")?;
        let supplied_image = image_path
            .map(|path| {
                let bytes = bounded_read(path, 64 * 1024)?;
                serde_json::from_slice::<conduit_host_make::HostImage>(&bytes)
                    .map_err(|_| "invalid canonical Make IMAGE artifact".to_string())
            })
            .transpose()?;
        let selection = if let Some(path) = residence_path {
            #[cfg(not(target_os = "linux"))]
            {
                let _ = path;
                return Err("selected Body residence requires Linux".into());
            }
            #[cfg(target_os = "linux")]
            {
                Selection::from_residence_source(
                    source,
                    path,
                    supplied_image.as_ref(),
                    recording_producer_path,
                )?
            }
        } else {
            let mut selection = Selection::from_source(source, running_target_id()?)?;
            if let Some(image) = supplied_image {
                image::check_image(source, &image)?;
                selection.host_image = Some(image);
            } else if let Some(prior) = &installation.selected_host_configuration {
                if prior.configuration_id == selection.configuration_id {
                    selection.host_image = prior.host_image.clone();
                } else if prior.host_image.is_some() {
                    return Err("changing IMAGE-bound configuration requires an explicit replacement --image".into());
                }
            }
            selection
        };
        if installation.selected_todo_checkpoint.is_some() {
            return Err(
                "scoped Todo checkpoint Host cannot initialize additional checked equipment".into(),
            );
        }
        Some(selection)
    } else {
        None
    };
    if let Some(selection) = &selection {
        selection.validate()?;
        selection.validate_speech_overlap(installation.selected_speech.as_ref())?;
    }
    #[cfg(target_os = "linux")]
    if let Some(next) = &selection {
        if residence_transition::commit_if_changed(
            state_dir,
            installation.selected_host_configuration.as_ref(),
            next,
        )? {
            if next.recording_producer.is_some() {
                println!("retained reviewed Recorder rotation for the next Boot");
            } else {
                println!("retained reviewed readonly residence workset for the next Boot");
            }
            return Ok(());
        }
        if next.residence_source.is_some() {
            let (prepared, _) = next.prepare_residence()?;
            super::owner::validate_residence_workset(state_dir, &prepared.source)?;
        }
    }
    installation.selected_host_configuration = selection;
    let bytes = serde_json::to_vec_pretty(&installation).map_err(|e| e.to_string())?;
    if bytes.len() > 64 * 1024 {
        return Err("installed Host selection exceeds retained installation bound".into());
    }
    write_json_atomic(&path, &installation)?;
    read_installation(&path)?;
    println!("retained checked Host configuration for the next Boot");
    Ok(())
}

#[cfg(test)]
#[path = "selected_host_configuration/tests.rs"]
mod tests;

#[cfg(all(test, target_os = "linux"))]
#[path = "selected_host_configuration/environment_recording_history_tests.rs"]
mod environment_recording_history_tests;

#[cfg(all(test, target_os = "linux"))]
pub(crate) use environment_recording_history_tests::{
    reopen_committed_recording, reopen_committed_recording_pair,
};

#[cfg(all(test, target_os = "linux"))]
pub(crate) use environment_recording_history_tests::host_fixture as environment_recording_history_host_fixture;

#[cfg(all(test, target_os = "linux"))]
pub(crate) use environment_recording_history_tests::host_fixture_64 as environment_recording_history64_host_fixture;
