//! Verify existing canonical Make artifacts and realize one selected IMAGE.
use super::*;
use conduit_core::{BootId, OfferGeneration};
use conduit_host_make::{verify_configuration_image, verify_image_binding, HostImage};
use conduit_std_host::{hosted_audio::HostedPlaybackSelection, StdHostConfig};
pub(super) fn check_image(
    source: &str,
    image: &HostImage,
) -> Result<CheckedHostConfiguration, String> {
    let checked = super::check(source)?;
    // Make's verifier accepts canonical or pretty HostImage JSON and checks
    // decoded payload/manifest identity. Bound this serialization before any
    // owned encoded Vec or verifier-owned decoded artifact can be created.
    let mut bytes = [0u8; 64 * 1024];
    let length = {
        let mut writer = std::io::Cursor::new(bytes.as_mut_slice());
        serde_json::to_writer(&mut writer, image)
            .map_err(|_| "canonical IMAGE exceeds its finite input frame")?;
        writer.position() as usize
    };
    verify_image_binding(image, &bytes[..length])
        .map_err(|_| "canonical IMAGE payload identity changed")?;
    verify_configuration_image(&checked, image, &conduit_workspace_make::catalog())?;
    Ok(checked)
}
impl Selection {
    #[cfg(all(target_os = "linux", feature = "native-display"))]
    pub(in crate::durable_host) fn configuration_id(&self) -> &str {
        &self.configuration_id
    }
    pub(in crate::durable_host) fn host_image(&self) -> Option<&HostImage> {
        self.host_image.as_ref()
    }
    pub(in crate::durable_host) fn requires_scanout(&self) -> Result<bool, String> {
        Ok(self
            .checked()?
            .configuration()
            .bases
            .iter()
            .any(|b| b.kind == "display/scanout" && b.initialization.is_some()))
    }
    #[cfg(all(target_os = "linux", feature = "native-display"))]
    pub(in crate::durable_host) fn scanout_parameters(
        &self,
    ) -> Result<Option<conduit_workspace_make::CheckedScanoutInitialization>, String> {
        if !self.requires_scanout()? {
            return Ok(None);
        }
        if self.host_image.is_none() {
            return Err("selected scanout requires its exact canonical --image".into());
        }
        let checked = self.checked()?;
        conduit_workspace_make::CheckedNativeMaskInitialization::from_configuration(&checked)?;
        conduit_workspace_make::CheckedScanoutInitialization::from_configuration(&checked).map(Some)
    }
    #[cfg(all(target_os = "linux", feature = "native-display"))]
    pub(in crate::durable_host) fn requires_native_input(&self) -> Result<bool, String> {
        let checked = self.checked()?;
        Ok(
            conduit_workspace_make::CheckedNativeMaskInitialization::from_configuration(&checked)?
                .input()
                .is_some(),
        )
    }
    pub(in crate::durable_host) fn prepare_playback(
        &self,
        boot: &BootId,
        generation: OfferGeneration,
    ) -> Result<Option<HostedPlaybackSelection>, String> {
        let checked = self.checked()?;
        let mut declarations = checked
            .configuration()
            .bases
            .iter()
            .filter(|b| b.kind == "audio/speaker" && b.initialization.is_some());
        let Some(base) = declarations.next() else {
            return Ok(None);
        };
        if declarations.next().is_some() {
            return Err("selected IMAGE requires one exact speaker".into());
        }
        playback::initialize_on(base.initialization.as_ref().unwrap(), boot, generation).map(Some)
    }
    pub(in crate::durable_host) fn initialize_image(
        &self,
        config: StdHostConfig,
        _installed: Option<(&Path, &crate::durable_host::Installation)>,
        #[cfg(all(target_os = "linux", feature = "native-display"))] scanout: Option<
            &mut conduit_linux_display::Scanout<'_>,
        >,
        #[cfg(all(target_os = "linux", feature = "native-display"))] native_images: Option<
            conduit_std_host::selected_native_mask::NativeMaskImageInitialization,
        >,
    ) -> Result<StdHost, String> {
        let image = self.host_image.as_ref().ok_or("selected IMAGE is absent")?;
        let checked = self.checked()?;
        let voice_base_selected = checked
            .configuration()
            .bases
            .iter()
            .any(|base| base.kind == conduit_std_offers::SPEECH_SYNTHESIZER_BASE);
        if voice_base_selected
            || _installed.is_some_and(|(_, value)| value.selected_speech.is_some())
        {
            let (root, installation) =
                _installed.ok_or("checked voice IMAGE requires installed equipment custody")?;
            let speech = installation
                .selected_speech
                .as_ref()
                .ok_or("checked voice IMAGE requires its selected artifact voice")?;
            if !voice_base_selected
                || checked.configuration().bases.iter().any(|base| {
                    !matches!(
                        base.kind.as_str(),
                        "timer/monotonic"
                            | conduit_std_offers::SPEECH_SYNTHESIZER_BASE
                            | conduit_std_offers::WAV_ARTIFACT_BASE
                    )
                })
            {
                return Err("installed artifact voice requires its own checked voice and WAV Bases".into());
            }
            let artifact_root = root.join("spoken-artifacts");
            std::fs::create_dir_all(&artifact_root)
                .map_err(|error| format!("create spoken artifact directory: {error}"))?;
            super::super::restrict_directory(&artifact_root)?;
            let (adapter, artifact) = speech.prepare_artifact_voice(&config, &artifact_root)?;
            return StdHost::from_selected_timer_and_artifact_voice_image(
                config,
                image,
                &conduit_workspace_make::catalog(),
                &checked,
                adapter,
                artifact,
            );
        }
        if checked
            .configuration()
            .bases
            .iter()
            .any(|base| base.kind == "audio/microphone")
        {
            if self.requires_scanout()?
                || checked.configuration().bases.iter().any(|base| {
                    base.initialization.is_some()
                        && !matches!(base.kind.as_str(), "audio/microphone" | "audio/speaker")
                })
            {
                return Err(
                    "selected microphone IMAGE requires its independent equipment scope".into(),
                );
            }
            let speaker = self.prepare_playback(&config.boot_id, config.offer_generation)?;
            return StdHost::from_selected_timer_and_finite_microphone_image(
                config,
                image,
                &conduit_workspace_make::catalog(),
                &checked,
                speaker.as_ref(),
            );
        }
        let ambient_selected = super::ambient::selected(&checked);
        #[cfg(target_os = "linux")]
        let ambient_cache = _installed
            .map(|(state_dir, installation)| {
                super::ambient::retained_source_cache(state_dir, installation, &checked)
            })
            .transpose()?
            .flatten();
        #[cfg(not(target_os = "linux"))]
        let ambient_cache = None;
        let has_base = |kind| {
            checked
                .configuration()
                .bases
                .iter()
                .any(|base| base.kind == kind && base.initialization.is_some())
        };
        let creche_selected = has_base(conduit_workspace_make::CRECHE_ENCOUNTER_BASE_KIND);
        let compiler_selected = has_base("language/source-compiler");
        let cpu_selected = has_base(conduit_workspace_make::CPU_BASE_KIND);
        if (compiler_selected || cpu_selected || creche_selected)
            && (!ambient_selected || self.requires_scanout()?)
        {
            return Err(
                "selected owner equipment requires the headless Ambient owner IMAGE".into(),
            );
        }
        for base in &checked.configuration().bases {
            #[cfg(all(target_os = "linux", target_env = "gnu", feature = "native-display"))]
            if base.kind == "locale/regional-preferences" && scanout.is_some() {
                let mask =
                    conduit_workspace_make::CheckedNativeMaskInitialization::from_configuration(
                        &checked,
                    )?;
                if mask.input().is_some() && mask.picture_frame() {
                    continue;
                }
            }
            if base.initialization.is_some()
                && !matches!(
                    base.kind.as_str(),
                    "audio/speaker"
                        | "speech/recognizer"
                        | "display/scanout"
                        | "viewer/visual-preferences"
                        | conduit_std_offers::AMBIENT_HOME_SOURCE_BASE
                        | conduit_std_offers::QUANTITY_OBSERVATION_FACE_BASE
                        | conduit_std_offers::REPORTED_GENERATION_FACE_BASE
                        | conduit_std_offers::ENVIRONMENT_RECORDING_HISTORY_BASE
                        | conduit_std_offers::ENVIRONMENT_RECORDING_PAIR_HISTORY_BASE
                        | conduit_std_offers::REPORTED_GENERATION_PAIR_FACE_BASE
                        | conduit_workspace_make::CPU_BASE_KIND
                        | "language/source-compiler"
                        | conduit_workspace_make::CRECHE_ENCOUNTER_BASE_KIND
                )
            {
                return Err(
                    "selected IMAGE cannot initialize this equipment or compiler composition"
                        .into(),
                );
            }
        }
        if has_base("speech/recognizer") {
            #[cfg(target_os = "linux")]
            {
                if checked
                    .configuration()
                    .bases
                    .iter()
                    .any(|base| base.kind != "speech/recognizer" && base.initialization.is_some())
                {
                    return Err(
                        "selected recognition IMAGE requires its independent equipment scope"
                            .into(),
                    );
                }
                let initialization = checked
                    .configuration()
                    .bases
                    .iter()
                    .find(|base| base.kind == "speech/recognizer")
                    .and_then(|base| base.initialization.as_ref())
                    .ok_or("selected recognition IMAGE lacks its initialization")?;
                let adapter = super::recognition::initialize(initialization)?;
                return StdHost::from_selected_timer_and_recognizer_image(
                    config,
                    image,
                    &conduit_workspace_make::catalog(),
                    &checked,
                    adapter,
                );
            }
            #[cfg(not(target_os = "linux"))]
            return Err("selected recognition IMAGE requires Linux".into());
        }
        let selected = self.prepare_playback(&config.boot_id, config.offer_generation)?;
        let quantity_selected = checked.configuration().bases.iter().any(|base| {
            matches!(
                base.kind.as_str(),
                conduit_std_offers::QUANTITY_OBSERVATION_FACE_BASE
                    | conduit_std_offers::REPORTED_GENERATION_FACE_BASE
                    | conduit_std_offers::REPORTED_GENERATION_PAIR_FACE_BASE
            ) && base.initialization.is_some()
        });
        if quantity_selected {
            if selected.is_some() || self.requires_scanout()? || ambient_selected {
                return Err("selected quantity projection does not support combined display, speaker or Ambient Bases".into());
            }
            #[cfg(target_os = "linux")]
            if super::environment_recording_history::selected(&checked) {
                return super::environment_recording_history::initialize(config, image, &checked);
            }
            if checked.configuration().bases.iter().any(|base| {
                matches!(
                    base.kind.as_str(),
                    conduit_std_offers::REPORTED_GENERATION_FACE_BASE
                        | conduit_std_offers::REPORTED_GENERATION_PAIR_FACE_BASE
                )
            }) {
                return Err(
                    "reported generation projection requires its selected recording Source".into(),
                );
            }
            return StdHost::from_selected_quantity_observation_image(
                config,
                image,
                &conduit_workspace_make::catalog(),
                &checked,
            );
        }
        #[cfg(all(target_os = "linux", feature = "native-display"))]
        if let Some(output) = scanout {
            let parameters =
                conduit_workspace_make::CheckedNativeMaskInitialization::from_configuration(
                    &checked,
                )?;
            let input = if parameters.input().is_some() {
                Some(output.prepared_input().map_err(|error| {
                    format!("configured native input lacks actual prepared owner:{error:?}")
                })?)
            } else {
                None
            };
            if ambient_selected {
                if native_images.is_some() {
                    return Err("joined Mask cache cannot share the local Ambient source".into());
                }
                if input.is_some() {
                    return Err("selected local Ambient/input composition is not yet admitted; native desktop requires its separately selected current owner route".into());
                }
                return super::ambient::initialize_with_display(
                    config,
                    image,
                    &checked,
                    parameters,
                    output,
                    selected.as_ref(),
                    ambient_cache,
                );
            }
            let catalog = conduit_workspace_make::catalog();
            return match (selected.as_ref(), native_images) {
                (Some(speaker), images) => {
                    StdHost::from_selected_timer_native_mask_with_equipment_and_playback_image(
                        config, image, &catalog, &checked, parameters, output, None, input, images,
                        speaker,
                    )
                }
                (None, Some(images)) => {
                    StdHost::from_selected_timer_native_mask_with_equipment_and_images_image(
                        config, image, &catalog, &checked, parameters, output, None, input, images,
                    )
                }
                (None, None) => StdHost::from_selected_timer_native_mask_with_equipment_image(
                    config, image, &catalog, &checked, parameters, output, None, input,
                ),
            };
        }
        if self.requires_scanout()? {
            return Err("selected scanout requires the native-display product feature and actual initialized output".into());
        }
        if ambient_selected {
            let cpu = cpu_selected
                .then(|| {
                    conduit_workspace_make::CheckedCpuInitialization::from_configuration(&checked)
                })
                .transpose()?
                .map(|selected| conduit_std_host::SelectedCpuWorkspace {
                    configuration_id: selected.configuration_id,
                    pool: selected.memory_pool,
                    bytes: selected.memory_bytes,
                });
            let compiler = if compiler_selected {
                #[cfg(target_os = "linux")]
                {
                    use conduit::source_check_worker::{
                        prepare_provider, SelectedSourceCheckScope,
                    };
                    let (root, installation) =
                        _installed.ok_or("compiler requires installed owner State")?;
                    let body = installation
                        .body_state
                        .as_ref()
                        .ok_or("compiler requires the retained owner Body")?;
                    let scope = SelectedSourceCheckScope::read(
                        root,
                        &config.host_id,
                        &body.body_id,
                        &installation.release_bundle_sha256,
                        checked.configuration_id(),
                    )?;
                    let (definition, budget, preparation_pool, prepare) =
                        prepare_provider(&config, image, &checked, scope)?;
                    Some(conduit_std_host::ImageImmediateSource {
                        definition,
                        preparation_pool,
                        budget,
                        prepare: Box::new(prepare),
                    })
                }
                #[cfg(not(target_os = "linux"))]
                return Err("selected compiler requires Linux owner custody".into());
            } else {
                None
            };
            let creche = if creche_selected {
                #[cfg(target_os = "linux")]
                {
                    let initialization = checked
                        .configuration()
                        .bases
                        .iter()
                        .find(|base| {
                            base.kind == conduit_workspace_make::CRECHE_ENCOUNTER_BASE_KIND
                        })
                        .and_then(|base| base.initialization.as_ref())
                        .ok_or("Crèche requires exact checked initialization")?;
                    Some(conduit::creche::image_slot(initialization)?)
                }
                #[cfg(not(target_os = "linux"))]
                return Err("selected Crèche requires Linux owner custody".into());
            } else {
                None
            };
            return super::ambient::initialize(
                config,
                image,
                &checked,
                selected.as_ref(),
                ambient_cache,
                super::ambient::OwnerEquipment {
                    compiler,
                    cpu,
                    creche,
                },
            );
        }
        if let Some(selected) = selected {
            StdHost::from_selected_timer_and_playback_image(
                config,
                image,
                &conduit_workspace_make::catalog(),
                &checked,
                &selected,
            )
        } else {
            StdHost::from_selected_timer_image(config, image, &conduit_workspace_make::catalog())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SOURCE: &str =
        include_str!("../../../../../targets/std/profiles/linux-computer.host.conduit");
    fn artifact() -> (HostImage, Vec<u8>) {
        let checked = super::super::check(SOURCE).unwrap();
        conduit_host_make::build_default_host_image(
            checked.profile().clone(),
            &conduit_workspace_make::catalog(),
            &conduit_workspace_make::package_set(),
            &conduit_host_make::BuildInputs {
                source_identity: "fixture/product-image".into(),
                toolchain_available: true,
            },
        )
        .unwrap()
    }
    #[test]
    fn supported_make_artifact_is_exactly_the_configure_input_schema() {
        // xtask host build writes these same returned pretty bytes to image.json.
        let (image, bytes) = artifact();
        assert!(bytes.len() <= 64 * 1024);
        let decoded: HostImage = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(decoded, image);
        check_image(SOURCE, &decoded).unwrap();
        assert!(check_image(&SOURCE.replace("67108864", "67108863"), &decoded).is_err());
        let mut forged = decoded;
        forged.manifest.image_id = "image/forged".into();
        assert!(check_image(SOURCE, &forged).is_err());
    }
    #[test]
    fn oversized_image_refuses_in_fixed_encoder_before_owned_verifier_decode() {
        let (mut image, _) = artifact();
        image.manifest.source_identity = "x".repeat(512 * 1024);
        assert_eq!(
            check_image(SOURCE, &image).unwrap_err(),
            "canonical IMAGE exceeds its finite input frame"
        );
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[test]
    fn explicit_image_selection_preserves_installation_and_refuses_under_active_lock() {
        let (manifest, state) = super::super::super::tests::fixture();
        let initial = super::super::super::install(&manifest, &state).unwrap();
        let source = state.join("selected.host.conduit");
        let image_path = state.join("image.json");
        let (_, bytes) = artifact();
        std::fs::write(&source, SOURCE).unwrap();
        std::fs::write(&image_path, bytes).unwrap();
        let key = state.join("retained-test-key");
        std::fs::write(&key, b"original synthetic key custody").unwrap();
        super::super::configure_with_image(&state, Some(&source), false, Some(&image_path))
            .unwrap();
        let selected = super::super::read_installation(&state.join("installation.json")).unwrap();
        assert_eq!(selected.host_id, initial.host_id);
        assert_eq!(
            serde_json::to_value(&selected.body_state).unwrap(),
            serde_json::to_value(&initial.body_state).unwrap()
        );
        assert_eq!(
            serde_json::to_value(&selected.joined_body_state).unwrap(),
            serde_json::to_value(&initial.joined_body_state).unwrap()
        );
        assert!(selected
            .selected_host_configuration
            .as_ref()
            .unwrap()
            .host_image()
            .is_some());
        assert_eq!(
            std::fs::read(&key).unwrap(),
            b"original synthetic key custody"
        );
        let before = std::fs::read(state.join("installation.json")).unwrap();
        let lock = super::super::owner_lock::acquire(&state).unwrap();
        assert!(super::super::configure_with_image(
            &state,
            Some(&source),
            false,
            Some(&image_path)
        )
        .is_err());
        drop(lock);
        std::fs::write(&image_path, b"{}").unwrap();
        assert!(super::super::configure_with_image(
            &state,
            Some(&source),
            false,
            Some(&image_path)
        )
        .is_err());
        assert_eq!(
            std::fs::read(state.join("installation.json")).unwrap(),
            before
        );
        std::fs::remove_dir_all(state.parent().unwrap()).unwrap();
    }
}
