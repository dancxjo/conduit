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
    conduit_semantic_catalog::install_seeded_text_flow_kind(startup, profiles)?;
    conduit_chat::install_seeded_body_chat_prompt_kind(startup, profiles)?;
    for kind in [
        conduit_std_offers::spoken_segment_forward_contract(),
        conduit_std_offers::playback_receipt_forward_contract(),
    ] {
        let name = kind.kind_id.as_str();
        startup.insert(conduit_plot::KindSignature {
            kind: name.into(),
            startup_parameters: Vec::new(),
        })?;
        startup.insert_fore(name, kind.checked_front())?;
        profiles
            .insert_kind(kind)
            .map_err(|error| format!("{error:?}"))?;
    }
    let text_kind = conduit_core::kind_id(conduit_text::TEXT_VALUE_KIND);
    let text_schema =
        conduit_core::StructuredInfoType::leaf(text_kind.clone()).map_err(|e| format!("{e:?}"))?;
    let message = conduit_core::CheckedValueContract::new(
        text_kind,
        conduit_chat::MAXIMUM_CHAT_MESSAGE_BYTES,
        vec![],
    )
    .map_err(|e| format!("{e:?}"))?;
    conduit_semantic_catalog::install_flow_merge_finite_kind(
        &message,
        &text_schema,
        startup,
        profiles,
    )?;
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
        let form = source
            .expand_named_for_authoring("spoken-reply-output")
            .unwrap();
        assert_eq!(form.expanded.gears.len(), 4);
        assert_eq!(form.expanded.connections.len(), 3);
        let speaker = source
            .expand_named_for_authoring("spoken-observed-output")
            .unwrap();
        assert_eq!(speaker.expanded.gears.len(), 3);
        assert_eq!(speaker.expanded.connections.len(), 2);
        assert_eq!(speaker.input_bindings[0].front_port_id.as_str(), "segments");
        assert_eq!(
            speaker.output_bindings[0].front_port_id.as_str(),
            "completion"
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
            "speech/synthesize",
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
    fn public_catalog_checks_and_expands_the_body_chat_face() {
        let source =
            super::super::parse(include_str!("../../../../plots/body-chat/main.conduit")).unwrap();
        source.check().unwrap();
        let form = source.expand_named_for_authoring("body-chat").unwrap();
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
    fn public_catalog_checks_the_committed_speech_chat_fore() {
        let source = super::super::parse(include_str!(
            "../../../../plots/body-chat/committed-speech.conduit"
        ))
        .unwrap();
        source.check().unwrap();
        let authored = source.expand_entry_for_authoring().unwrap();
        assert_eq!(authored.expanded.name, "resident-body-chat");
        assert_eq!(authored.input_bindings.len(), 2);
        let expanded = &authored.expanded;
        let gear = |kind| {
            &expanded
                .gears
                .iter()
                .find(|gear| gear.kind_id.as_str() == kind)
                .unwrap()
                .gear_id
        };
        let wired = |src, output, dest, input| {
            expanded.connections.iter().any(|cord| {
                &cord.source_gear_id == src
                    && cord.source_port_id.as_str() == output
                    && &cord.sink_gear_id == dest
                    && cord.sink_port_id.as_str() == input
            })
        };
        let model = gear(conduit_ai::LLM_GENERATE_REPLY_EVENTS_KIND);
        let feedback = gear(conduit_semantic_catalog::SEEDED_TEXT_FLOW_KIND);
        let prompt = gear(conduit_chat::SEEDED_BODY_CHAT_PROMPT_KIND);
        let completed = gear("llm/completed-reply-to-text");
        let commits = gear("speech/commit-streaming-replies");
        let face = gear(conduit_chat::CHAT_AUTHORED_STATE_KIND);
        let startup = expanded
            .connections
            .iter()
            .find(|cord| &cord.sink_gear_id == feedback && cord.sink_port_id.as_str() == "seed")
            .unwrap();
        let seed = expanded
            .gears
            .iter()
            .find(|gear| gear.gear_id == startup.source_gear_id)
            .unwrap();
        let [program] = seed.configuration.as_slice() else {
            panic!("one checked seed expression program");
        };
        let conduit_core::ConfigurationValue::Text(program) = &program.value else {
            panic!("the seed expression has a portable program");
        };
        let program = conduit_plot::PortableExpressionProgram::from_canonical_hex(program).unwrap();
        let offer =
            conduit_std_offers::pure_expression_std_offer(&program, seed.inputs[0].temporal)
                .unwrap();
        assert!(seed.accepts_realization(&offer));
        assert!(wired(
            gear("body/wake"),
            "pulse",
            &seed.gear_id,
            seed.inputs[0].port_id.as_str()
        ));
        assert!(wired(model, "result", completed, "reply"));
        assert!(wired(completed, "text", feedback, "next"));
        assert!(wired(feedback, "current", prompt, "response"));
        assert!(wired(model, "result", commits, "generated"));
        assert!(wired(commits, "segments", face, "body-reply"));

        assert!(authored
            .expanded
            .gears
            .iter()
            .any(|gear| { gear.kind_id.as_str() == conduit_chat::CHAT_AUTHORED_STATE_KIND }));
        assert!(authored
            .expanded
            .gears
            .iter()
            .any(|gear| { gear.kind_id.as_str() == conduit_ai::LLM_GENERATE_REPLY_EVENTS_KIND }));
        assert!(authored
            .expanded
            .gears
            .iter()
            .any(|gear| gear.kind_id.as_str() == conduit_semantic_catalog::FLOW_MERGE_FINITE_KIND));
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
    fn public_catalog_checks_and_expands_finite_microphone_capture() {
        let source = super::super::parse(
            r#"
plot microphone-capture-rehearsal (
    pcm: PcmFrames...| >>
) {
    microphone: media/capture-microphone-pcm
    "capture" >> microphone.request
    microphone.pcm >> pcm
}
"#,
        )
        .unwrap();
        source.check().unwrap();
        let authored = source.expand_entry_for_authoring().unwrap();
        assert!(authored.expanded.gears.iter().any(|gear| {
            gear.kind_id.as_str() == conduit_semantic_catalog::MICROPHONE_PCM_SOURCE_KIND
        }));
        let [output] = authored.output_bindings.as_slice() else {
            panic!("finite capture must expose one PCM output");
        };
        assert_eq!(output.front_port_id.as_str(), "pcm");
        assert_eq!(output.gear_port_id.as_str(), "pcm");
    }

    #[test]
    fn public_catalog_checks_standing_microphone_through_committed_turns() {
        let source = super::super::parse(include_str!(
            "../../../../plots/live-transcript/utterances.conduit"
        ))
        .unwrap();
        source.check().unwrap();
        let authored = source
            .expand_named_for_authoring("standing-microphone-committed-speech-input")
            .unwrap();
        let gears = authored
            .expanded
            .gears
            .iter()
            .map(|gear| gear.kind_id.as_str())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            gears,
            std::collections::BTreeSet::from([
                "media/capture-pcm-until-stop",
                "speech/endpoint-to-clips",
                "speech/recognize-clips",
                "speech/results-to-events",
                "speech/commit-recognized-turn",
            ])
        );
        let [stop] = authored.front.inputs() else {
            panic!("standing perception must expose one normal stop");
        };
        assert_eq!(stop.port_id.as_str(), "stop");
        assert_eq!(stop.value_kind.as_str(), conduit_core::EMPTY_INFO_ID);
        let [turn] = authored.front.outputs() else {
            panic!("standing perception must expose one committed turn Flow");
        };
        assert_eq!(turn.port_id.as_str(), "turn");
        assert_eq!(
            turn.value_kind.as_str(),
            conduit_tongues::CHAT_MESSAGE_VALUE_KIND
        );
        assert_eq!(
            turn.temporal,
            conduit_core::PortTemporal::Flow { closes: true }
        );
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
        assert!(authored
            .expanded
            .gears
            .iter()
            .any(|gear| gear.kind_id.as_str() == "face/text"));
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
            assert!(mask
                .expanded
                .gears
                .iter()
                .any(|gear| gear.kind_id.as_str() == kind));
        }
    }
}
