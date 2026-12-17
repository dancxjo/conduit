//! Stage checked speech, capture and speaker equipment before publishing the Host offer.
use super::*;

impl Selection {
    pub(super) fn initialize_selected_audio(
        &self,
        config: &StdHostConfig,
        image: &HostImage,
        checked: &CheckedHostConfiguration,
        installed: Option<(&Path, &crate::durable_host::Installation)>,
    ) -> Result<Option<StdHost>, String> {
        let voice_base_selected = checked
            .configuration()
            .bases
            .iter()
            .any(|base| base.kind == conduit_std_offers::SPEECH_SYNTHESIZER_BASE);
        if voice_base_selected
            || installed.is_some_and(|(_, value)| value.selected_speech.is_some())
        {
            let (root, installation) =
                installed.ok_or("checked voice IMAGE requires installed equipment custody")?;
            let speech = installation
                .selected_speech
                .as_ref()
                .ok_or("checked voice IMAGE requires its selected artifact voice")?;
            if !voice_base_selected
                || self.requires_scanout()?
                || checked.configuration().bases.iter().any(|base| {
                    !matches!(
                        base.kind.as_str(),
                        "timer/monotonic"
                            | "audio/microphone"
                            | "audio/speaker"
                            | conduit_std_offers::SPEECH_SYNTHESIZER_BASE
                            | conduit_std_offers::WAV_ARTIFACT_BASE
                    )
                })
            {
                return Err(
                    "installed artifact voice requires checked voice and WAV Bases on a headless audio IMAGE".into(),
                );
            }
            let artifact_root = root.join("spoken-artifacts");
            std::fs::create_dir_all(&artifact_root)
                .map_err(|error| format!("create spoken artifact directory: {error}"))?;
            crate::durable_host::restrict_directory(&artifact_root)?;
            let (adapter, artifact) = speech.prepare_artifact_voice(config, &artifact_root)?;
            let speaker = self.prepare_playback(&config.boot_id, config.offer_generation)?;
            return StdHost::from_selected_artifact_voice_and_audio_image(
                config.clone(),
                image,
                &conduit_workspace_make::catalog(),
                checked,
                adapter,
                artifact,
                speaker.as_ref(),
            )
            .map(Some);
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
                config.clone(),
                image,
                &conduit_workspace_make::catalog(),
                checked,
                speaker.as_ref(),
            )
            .map(Some);
        }
        Ok(None)
    }
}
