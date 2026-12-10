//! Portable conversation meaning for public authoring, without provider offers.

use conduit_plot::{ProfileCatalog, StartupCatalog};

pub(super) fn install(
    startup: &mut StartupCatalog,
    profiles: &mut ProfileCatalog,
) -> Result<(), String> {
    conduit_semantic_catalog::install_microphone_clip_catalogs(startup, profiles)?;
    conduit_tongues::install_speech_recognition_catalog(startup, profiles)?;
    // The sound catalog owns audio/play; do not install it a second time.
    conduit_tongues::install_speech_synthesis_catalog(startup, profiles)?;
    conduit_tongues::install_speech_commit_catalog(startup, profiles)?;
    conduit_chat::install_body_chat_catalog(startup, profiles)?;
    let addressed_text = conduit_core::CheckedValueContract::new(
        conduit_core::kind_id(conduit_text::TEXT_VALUE_KIND),
        conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES as u32,
        Vec::new(),
    )
    .map_err(|error| format!("finite admission Text envelope: {error:?}"))?;
    conduit_semantic_catalog::install_flow_drain_kinds(startup, profiles)?;
    conduit_semantic_catalog::install_flow_admission_kind(&addressed_text, startup, profiles)?;
    conduit_ai::install_llm_semantic_catalog(startup, profiles)?;
    conduit_ai::install_model_text_catalog(startup, profiles)?;
    // The existing sound catalog also owns push-to-talk capture.
    Ok(())
}

#[cfg(test)]
mod tests {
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
        assert!(authored
            .expanded
            .gears
            .iter()
            .any(|gear| gear.kind_id.as_str() == "face/text"));
    }

    #[test]
    fn pete_checks_as_one_ordinary_conversation_plot() {
        let source = super::super::parse(include_str!(
            "../../../../plots/pete-conversation/main.conduit"
        ))
        .unwrap();
        source.check().unwrap();
        let checked = source.expand_entry_for_authoring().unwrap();
        for kind in [
            "media/listen-microphone-pcm",
            "speech/endpoint-windows",
            "speech/recognize-committed-clips",
            "speech/addressed-clip-to-text",
            "llm/generate-flow",
            "speech/commit-generated-replies",
            "speech/synthesize-stream",
            "audio/convert-pcm-flow",
            "audio/continuous-play",
        ] {
            assert!(
                checked
                    .expanded
                    .gears
                    .iter()
                    .any(|gear| gear.kind_id.as_str() == kind),
                "missing {kind}"
            );
        }
    }

    #[test]
    fn renewable_pete_places_turn_admission_before_generation() {
        let source = super::super::parse(include_str!(
            "../../../../plots/pete-conversation/renewable.conduit"
        ))
        .unwrap();
        source.check().unwrap();
        let authored = source.expand_entry_for_authoring().unwrap();
        let expanded = &authored.expanded;
        assert_eq!(expanded.name, "pete-renewable-conversation");
        let prompt = expanded
            .gears
            .iter()
            .find(|gear| gear.kind_id.as_str() == "body/chat-prompt-finite")
            .unwrap();
        assert!(prompt.configuration.iter().any(|entry| {
            entry.key.as_str() == "responder-name"
                && entry.value == conduit_core::ConfigurationValue::Text("Pete".into())
        }));
        assert!(authored.output_bindings.is_empty());
        for kind in [
            "flow/admit-finite",
            "flow/drain-empty",
            "audio/drain-reply-playback-completions",
            "body/conversation-context-snapshot",
            "body/chat-prompt-finite",
            "media/capture-pcm-until-stop",
            "audio/play-observed-pcm-replies",
        ] {
            assert!(expanded
                .gears
                .iter()
                .any(|gear| gear.kind_id.as_str() == kind));
        }
        assert!(expanded.connections.iter().any(|cord| {
            cord.source_port_id.as_str() == "exhausted" && cord.sink_port_id.as_str() == "stop"
        }));
        assert!(expanded.connections.iter().any(|cord| {
            cord.source_port_id.as_str() == "admitted" && cord.sink_port_id.as_str() == "message"
        }));
    }

    #[test]
    fn pete_two_host_layout_has_four_bounded_cross_host_values() {
        use std::collections::BTreeMap;
        let source = super::super::parse(include_str!(
            "../../../../plots/pete-conversation/main.conduit"
        ))
        .unwrap();
        let checked = source.expand_entry_for_authoring().unwrap();
        let gear_name =
            |id: &conduit_core::GearId| id.as_str().rsplit('/').next().unwrap().to_owned();
        let owners = ["capture", "context", "prompt", "convert", "speaker"];
        let by_name: BTreeMap<_, _> = checked
            .expanded
            .gears
            .iter()
            .map(|gear| (gear_name(&gear.gear_id), &gear.gear_id))
            .collect();
        assert_eq!(by_name.len(), checked.expanded.gears.len());
        let members = [
            "endpoint",
            "recognize",
            "speech-text",
            "model",
            "reply-text",
            "commit",
            "voice",
        ];
        let owner_gears: Vec<_> = owners.iter().map(|name| by_name[*name]).collect();
        let member_gears: Vec<_> = members.iter().map(|name| by_name[*name]).collect();
        let candidate = [
            (
                "capture",
                "pcm",
                "endpoint",
                "frames",
                conduit_std_offers::MICROPHONE_PCM_BLOCK_BYTES,
            ),
            (
                "speech-text",
                "text",
                "prompt",
                "message",
                conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES as u32,
            ),
            (
                "prompt",
                "request",
                "model",
                "request",
                conduit_chat::MAXIMUM_BODY_CHAT_PROMPT_BYTES as u32,
            ),
            (
                "voice",
                "audio",
                "convert",
                "audio",
                conduit_std_offers::RYAN_PCM_BLOCK_BYTES,
            ),
        ];
        let mut queues = Vec::new();
        let mut observed = BTreeMap::new();
        for cord in &checked.expanded.connections {
            let from = gear_name(&cord.source_gear_id);
            let to = gear_name(&cord.sink_gear_id);
            let matched = candidate.iter().find(|(source, output, sink, input, _)| {
                from == *source
                    && to == *sink
                    && cord.source_port_id.as_str() == *output
                    && cord.sink_port_id.as_str() == *input
            });
            if let Some((source, _, sink, _, bytes)) = matched {
                assert_ne!(owners.contains(source), owners.contains(sink));
                assert!(observed.insert((*source, *sink), *bytes).is_none());
                queues.push(serde_json::json!({
                    "source": cord.source_gear_id,
                    "source_port": cord.source_port_id,
                    "sink": cord.sink_gear_id,
                    "sink_port": cord.sink_port_id,
                    "items": 1,
                    "bytes": bytes,
                }));
            } else if owners.contains(&from.as_str()) != owners.contains(&to.as_str()) {
                // The capture trigger is an authored literal assigned beside its consumer.
                assert_eq!(
                    (to.as_str(), cord.sink_port_id.as_str()),
                    ("capture", "request")
                );
            }
        }
        assert_eq!(observed.len(), candidate.len());
        println!(
            "{}",
            serde_json::json!({
                "checked_plot": checked.expanded.checked_plot_id,
                "owner_gears": owner_gears,
                "member_gears": member_gears,
                "cross_host_queues": queues,
            })
        );
    }

    #[test]
    fn conversation_registration_does_not_accept_an_unknown_provider_kind() {
        let source =
            super::super::parse("plot unknown { model: ollama/ambient-generate }.").unwrap();
        assert!(source.check().is_err());
    }
}
