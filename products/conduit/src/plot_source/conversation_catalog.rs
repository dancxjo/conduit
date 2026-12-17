//! Portable conversation meaning for public authoring, without provider offers.

use conduit_plot::{ProfileCatalog, StartupCatalog};

pub(super) fn install(
    startup: &mut StartupCatalog,
    profiles: &mut ProfileCatalog,
) -> Result<(), String> {
    conduit_semantic_catalog::install_microphone_pcm_catalogs(startup, profiles)?;
    conduit_tongues::install_speech_recognition_catalog(startup, profiles)?;
    conduit_face::install_spoken_mask_catalog(startup, profiles)?;
    // The sound catalog owns audio/play; do not install it a second time.
    conduit_tongues::install_speech_synthesis_catalog(startup, profiles)?;
    conduit_tongues::install_speech_commit_catalog(startup, profiles)?;
    conduit_chat::install_browser_chat_catalogs(startup, profiles)?;
    conduit_semantic_catalog::install_value_primitive_catalogs(startup, profiles)?;
    conduit_chat::install_body_chat_catalog(startup, profiles)?;
    conduit_ai::install_llm_semantic_catalog(startup, profiles)?;
    conduit_ai::install_model_text_catalog(startup, profiles)?;
    // The existing sound catalog also owns push-to-talk capture.
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn public_catalog_checks_the_ordered_spoken_reply_form() {
        let source = super::super::parse(include_str!(
            "../../../../plots/spoken-reply-output/main.conduit"
        ))
        .unwrap();
        source.check().unwrap();
        let form = source.expand_entry_for_authoring().unwrap();
        assert_eq!(form.expanded.gears.len(), 5);
        assert_eq!(form.expanded.connections.len(), 5);
        use conduit_core::{port_id, FrontValueLocation};
        let speech = conduit_std_offers::generated_reply_speech_commit_offer().checked_front();
        let playback = conduit_std_offers::reply_playback_verifier_offer().checked_front();
        let authored_replies = form
            .front
            .value_contract(&FrontValueLocation::Input(port_id("replies")))
            .expect("bounded authored reply input");
        assert_eq!(
            Some(authored_replies),
            speech.value_contract(&FrontValueLocation::Input(port_id("generated")))
        );
        let authored_completion = form
            .front
            .value_contract(&FrontValueLocation::Output(port_id("completion")))
            .expect("bounded authored verified completion");
        assert_eq!(
            Some(authored_completion),
            playback.value_contract(&FrontValueLocation::Output(port_id("completion")))
        );
    }

    #[test]
    fn public_catalog_admits_the_shipped_generative_spoken_mask_as_an_ordinary_form() {
        let source = super::super::parse(include_str!(
            "../../../../plots/spoken-generative-mask/main.conduit"
        ))
        .unwrap();
        source.check().unwrap();
        let form = source.expand_entry_for_authoring().unwrap();
        assert_eq!(form.expanded.name, "spoken-generative");
        conduit_face::MaskPlot::admit(&form).unwrap();
        for kind in [
            "face/adapt-generative-request",
            "face/retain-generated-validation",
            "face/generated-manifestation-speech-stream",
            "speech/commit-generated-text",
            "speech/synthesize-stream",
            "face/artifact-acknowledged-show",
        ] {
            assert!(
                form.expanded
                    .gears
                    .iter()
                    .any(|gear| gear.kind_id.as_str() == kind),
                "missing {kind}"
            );
        }
    }

    #[test]
    fn public_catalog_admits_the_deterministic_speaker_mask() {
        let checked = super::super::parse(include_str!(
            "../../../../plots/spoken-direct-speaker/main.conduit"
        ))
        .unwrap();
        checked.check().unwrap();
        let mask = checked.expand_entry_for_authoring().unwrap();
        conduit_face::MaskPlot::admit(&mask).unwrap();
        let audio_sinks: std::collections::BTreeSet<_> = mask
            .expanded
            .connections
            .iter()
            .filter(|cord| cord.source_port_id.as_str() == "converted")
            .map(|cord| cord.sink_gear_id.as_str())
            .collect();
        assert_eq!(audio_sinks.len(), 2);
        for kind in [
            "face/direct-face-wording",
            "face/direct-artifact-show",
            "audio/play",
        ] {
            assert!(
                mask.expanded
                    .gears
                    .iter()
                    .any(|gear| gear.kind_id.as_str() == kind)
            );
        }
    }

    #[test]
    fn public_catalog_checks_and_expands_the_body_chat_face() {
        let source =
            super::super::parse(include_str!("../../../../plots/body-chat/main.conduit")).unwrap();
        source.check().unwrap();
        let form = source.expand_entry_for_authoring().unwrap();
        assert_eq!(form.expanded.name, "body-chat");
        for kind in [
            "chat/state",
            "chat/submit",
            "body/chat-prompt",
            "llm/generate-reply-events",
            "llm/completed-reply-to-text",
        ] {
            assert!(
                form.expanded
                    .gears
                    .iter()
                    .any(|gear| gear.kind_id.as_str() == kind),
                "missing {kind}"
            );
        }
    }

    #[test]
    fn public_catalog_checks_and_expands_the_complete_shipped_conversation() {
        let source = super::super::parse(include_str!(
            "../../../../plots/live-conversation/main.conduit"
        ))
        .unwrap();
        source.check().unwrap();
        let authored = source.expand_entry_for_authoring().unwrap();
        assert_eq!(authored.expanded.name, "spoken-live-conversation");
        for kind in [
            "speech/recognize-stream",
            "speech/commit-recognized-turn",
            "llm/generate-stream",
            "speech/commit-generated-text",
            "speech/synthesize-stream",
            "audio/capture-push-to-talk",
            "audio/play",
        ] {
            assert!(
                authored
                    .expanded
                    .gears
                    .iter()
                    .any(|gear| gear.kind_id.as_str() == kind),
                "missing {kind}"
            );
        }
    }

    #[test]
    fn public_catalog_checks_and_expands_the_committed_transcript() {
        let source = super::super::parse(include_str!(
            "../../../../plots/live-transcript/main.conduit"
        ))
        .unwrap();
        source.check().unwrap();
        let authored = source.expand_entry_for_authoring().unwrap();
        assert_eq!(authored.expanded.name, "live-transcript");
        assert!(
            authored
                .expanded
                .gears
                .iter()
                .any(|gear| gear.kind_id.as_str() == "face/text")
        );
    }

    #[test]
    fn windowed_speech_input_preserves_the_committed_message_boundary() {
        let source = format!(
            "{}\n{}",
            include_str!("../../../../plots/live-transcript/main.conduit"),
            r#"plot windowed-input-proof (
                >> audio: PcmFrames...|
                turn: ChatMessage...| >>
            ) {
                input: windowed-committed-speech-input
                audio >> input.audio
                input.turn >> turn
            }"#
        );
        let source = super::super::parse(&source).unwrap();
        source.check().unwrap();
        let authored = source.expand_entry_for_authoring().unwrap();
        assert_eq!(authored.expanded.name, "windowed-input-proof");
        assert_eq!(
            authored
                .expanded
                .gears
                .iter()
                .map(|gear| gear.kind_id.as_str())
                .collect::<std::collections::BTreeSet<_>>(),
            std::collections::BTreeSet::from([
                "speech/endpoint-windows",
                "speech/recognize-windows",
                "speech/commit-recognized-turn",
            ]),
        );
    }

    #[test]
    fn microphone_speech_input_composes_capture_and_committed_turns() {
        let source = format!(
            "{}\n{}",
            include_str!("../../../../plots/live-transcript/main.conduit"),
            r#"plot microphone-speech-proof (
                >> request: Text
                turn: ChatMessage...| >>
            ) {
                input: microphone-committed-speech-input
                request >> input.request
                input.turn >> turn
            }"#
        );
        let source = super::super::parse(&source).unwrap();
        source.check().unwrap();
        let authored = source.expand_entry_for_authoring().unwrap();
        assert_eq!(
            authored
                .expanded
                .gears
                .iter()
                .map(|gear| gear.kind_id.as_str())
                .collect::<std::collections::BTreeSet<_>>(),
            std::collections::BTreeSet::from([
                "media/capture-microphone-pcm",
                "speech/commit-recognized-turn",
                "speech/endpoint-windows",
                "speech/recognize-windows",
            ]),
        );
    }

    #[test]
    fn standing_microphone_keeps_committed_speech_on_a_closing_flow() {
        let source = format!(
            "{}\n{}",
            include_str!("../../../../plots/live-transcript/main.conduit"),
            r#"plot standing-input-proof (
                >> stop: Empty
                turn: ChatMessage...| >>
            ) {
                input: standing-microphone-committed-speech-input
                stop >> input.stop
                input.turn >> turn
            }"#
        );
        let source = super::super::parse(&source).unwrap();
        source.check().unwrap();
        let authored = source.expand_entry_for_authoring().unwrap();
        assert_eq!(
            authored
                .expanded
                .gears
                .iter()
                .map(|gear| gear.kind_id.as_str())
                .collect::<std::collections::BTreeSet<_>>(),
            std::collections::BTreeSet::from([
                "media/capture-pcm-until-stop",
                "speech/endpoint-windows",
                "speech/recognize-windows",
                "speech/commit-recognized-turn",
            ]),
        );
    }

    #[test]
    fn installed_catalog_expands_both_shipped_episode_memory_loops() {
        for (source, compose) in [
            (
                include_str!("../../../../plots/episode-loop/main.conduit"),
                "body/episode-compose",
            ),
            (
                include_str!("../../../../plots/experience-episode-loop/main.conduit"),
                "body/episode-compose-experience",
            ),
        ] {
            let program = super::super::parse(source).unwrap();
            let form = program.expand_entry_for_authoring().unwrap();
            for kind in [
                compose,
                "body/episode-memory",
                "body/episode-retain",
                "llm/generate-flow",
            ] {
                assert!(
                    form.expanded
                        .gears
                        .iter()
                        .any(|gear| gear.kind_id.as_str() == kind),
                    "missing {kind}"
                );
            }
        }
    }

    #[test]
    fn conversation_registration_does_not_accept_an_unknown_provider_kind() {
        let source =
            super::super::parse("plot unknown { model: ollama/ambient-generate }.").unwrap();
        assert!(source.check().is_err());
    }
}
