//! Canonical live-conversation Plot conformance across semantic owners.

use conduit_core::{
    ArtifactId, BaseImplementationId, BootId, CapabilityId, CapabilityLimits, CapabilityOffer,
    ExecutionProfileId, HostAdvertisement, HostId, HostProfileId, ImplementationId, Kind, LineId,
    LinkBindingId, LinkEndpointId, OfferGeneration, PortTemporal, SignId, PROTOCOL_VERSION,
};
use conduit_planner::{PlacementChoice, PlacementChoices, PlanningOptions};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ProfileCatalog, StartupCatalog,
};
use std::collections::BTreeMap;

fn catalogs() -> (StartupCatalog, ProfileCatalog) {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    startup
        .insert_value_kind_alias(
            "PcmFrames",
            conduit_core::kind_id(conduit_audio::AUDIO_PCM_INFO_ID),
        )
        .unwrap();
    conduit_semantic_catalog::install_text_pipeline_catalogs(&mut startup, &mut profile).unwrap();
    conduit_semantic_catalog::install_microphone_pcm_catalogs(&mut startup, &mut profile).unwrap();
    conduit_tongues::install_speech_recognition_catalog(&mut startup, &mut profile).unwrap();
    conduit_tongues::install_speech_catalogs(&mut startup, &mut profile).unwrap();
    conduit_semantic_catalog::install_audio_capture_push_to_talk_catalog(
        &mut startup,
        &mut profile,
    )
    .unwrap();
    conduit_chat::install_body_chat_catalog(&mut startup, &mut profile).unwrap();
    conduit_chat::install_committed_chat_face_catalog(
        &mut startup,
        &mut profile,
        conduit_tongues::CHAT_MESSAGE_VALUE_KIND,
        conduit_tongues::SPEAKABLE_TEXT_VALUE_KIND,
    )
    .unwrap();
    conduit_chat::install_committed_chat_turns_face_catalog(
        &mut startup,
        &mut profile,
        conduit_tongues::CHAT_MESSAGE_VALUE_KIND,
        conduit_tongues::COMMITTED_TURN_SPEECH_VALUE_KIND,
    )
    .unwrap();
    conduit_face::install_mask_plot_value_aliases(&mut startup).unwrap();
    conduit_ai::install_llm_semantic_catalog(&mut startup, &mut profile).unwrap();
    conduit_ai::install_model_text_catalog(&mut startup, &mut profile).unwrap();
    (startup, profile)
}

#[test]
fn canonical_live_conversation_is_one_reviewed_temporal_plot() {
    let source = include_str!("../../../plots/live-conversation/main.conduit");
    let (startup, profile) = catalogs();

    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let authored =
        expand_canonical_plot_for_authoring(&checked, "live-conversation", &profile).unwrap();
    assert_eq!(
        authored.front.inputs()[0].temporal,
        PortTemporal::Flow { closes: true }
    );
    assert_eq!(
        authored.front.outputs()[0].temporal,
        PortTemporal::Flow { closes: true }
    );
    let kinds = authored
        .expanded
        .gears
        .iter()
        .map(|gear| gear.kind_id.as_str())
        .collect::<Vec<_>>();
    for expected in [
        conduit_tongues::STREAMING_SPEECH_RECOGNIZE_KIND,
        conduit_tongues::COMMIT_RECOGNIZED_TURN_KIND,
        conduit_chat::BODY_CONVERSATION_CONTEXT_KIND,
        conduit_chat::BODY_CHAT_TURN_PROMPT_KIND,
        conduit_ai::LLM_STREAM_GENERATE_KIND,
        conduit_ai::GENERATED_CHUNK_TO_TEXT_KIND,
        conduit_tongues::SPEECH_COMMIT_KIND,
        conduit_tongues::SPEECH_SYNTHESIZE_STREAM_KIND,
    ] {
        assert!(
            kinds.contains(&expected),
            "canonical Plot omitted {expected}"
        );
    }
    let lower = source.to_ascii_lowercase();
    for forbidden in [
        "whisper",
        "ollama",
        "alsa",
        "webaudio",
        "browser",
        "host",
        "socket",
        "conduit-test",
        "wav",
    ] {
        assert!(
            !lower.contains(forbidden),
            "canonical Plot contains {forbidden}"
        );
    }
}

#[test]
fn live_chat_face_routes_committed_text_without_acoustic_effects() {
    let source = include_str!("../../../plots/live-conversation/main.conduit");
    let (startup, profile) = catalogs();
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let plot = expand_canonical_plot_for_authoring(&checked, "live-chat-face", &profile).unwrap();
    let [face] = plot.front.outputs() else {
        panic!("expected one semantic Face output");
    };
    assert_eq!(face.value_kind.as_str(), conduit_face::FACE_VALUE_KIND);
    assert_eq!(face.temporal, PortTemporal::Flow { closes: true });
    let kinds = plot.expanded.gears.iter().map(|gear| gear.kind_id.as_str());
    assert!(kinds
        .clone()
        .any(|kind| kind == conduit_chat::COMMITTED_CHAT_FACE_KIND));
    assert!(!kinds
        .clone()
        .any(|kind| kind == conduit_tongues::SPEECH_SYNTHESIZE_STREAM_KIND));
}

#[test]
fn committed_speech_input_exposes_the_turn_before_text_projection() {
    let source = include_str!("../../../plots/live-transcript/main.conduit");
    let (startup, profile) = catalogs();

    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let authored =
        expand_canonical_plot_for_authoring(&checked, "committed-speech-input", &profile).unwrap();
    let [turn] = authored.front.outputs() else {
        panic!("expected one committed turn output");
    };
    assert_eq!(turn.port_id.as_str(), "turn");
    assert_eq!(
        turn.value_kind.as_str(),
        conduit_tongues::CHAT_MESSAGE_VALUE_KIND
    );
    assert_eq!(turn.temporal, PortTemporal::Flow { closes: true });
    let mut kinds = authored
        .expanded
        .gears
        .iter()
        .map(|gear| gear.kind_id.as_str())
        .collect::<Vec<_>>();
    kinds.sort_unstable();
    assert_eq!(
        kinds,
        [
            conduit_tongues::COMMIT_RECOGNIZED_TURN_KIND,
            conduit_tongues::STREAMING_SPEECH_RECOGNIZE_KIND
        ]
    );
}

fn synthetic_offer(definition: &Kind, host: &str) -> CapabilityOffer {
    let slug = definition.kind_id.as_str().replace('/', "-");
    let mut offered = conduit_core::capability_offer_from_parts! {
        semantic_contract: definition.semantic_contract(),
        startup_parameters: definition.startup_parameters.clone(),
        shorthand: definition.shorthand.clone(),
        capability_id: CapabilityId::from(format!("proof-{host}-{slug}")),
        kind_id: definition.kind_id.clone(),
        kind_contract_revision: definition.kind_contract_revision.clone(),
        implementation: conduit_core::ImplementationOffer {
            execution_profile_id: ExecutionProfileId::from("proof/live-conversation@1"),
            implementation_id: ImplementationId::from(format!("proof/{host}/{slug}@1")),
            artifact_id: ArtifactId::from(format!("proof/{host}/{slug}-artifact@1")),
        },
        inputs: definition.inputs.clone(),
        outputs: definition.outputs.clone(),
        host_calls: vec![],
        resource_requirements: vec![],
        authority_requirements: vec![],
        limits: CapabilityLimits {
            max_active_instances: 2,
            max_queue_items: 32,
            max_queue_bytes: 262_144,
        },
    };
    if definition.semantic_laws.iter().any(|law| {
        matches!(law,
            conduit_core::KindSemanticLaw::RealizationRequirement { property_profile, .. }
                if property_profile == &conduit_language::language_coverage_profile()
        )
    }) {
        use conduit_plot::rust_binding::BoundedSequence;
        let coverage = conduit_language::LanguageCoverage::new(
            offered.implementation.artifact_id.as_str().into(),
            BoundedSequence::try_from_iter([conduit_language::LanguageId::new(
                "language/english".into(),
            )
            .unwrap()])
            .unwrap(),
            BoundedSequence::try_from_iter([]).unwrap(),
            "live-conversation-english-fixture@1".into(),
            BoundedSequence::try_from_iter([]).unwrap(),
            false,
        )
        .unwrap();
        offered.realization_properties =
            vec![conduit_language::language_coverage_property(coverage).unwrap()];
    }
    offered
}

fn proof_host(name: &str, definitions: &[&Kind]) -> HostAdvertisement {
    HostAdvertisement {
        declared_name: None,
        protocol_version: PROTOCOL_VERSION,
        host_id: HostId::from(format!("host/live-{name}")),
        boot_id: BootId::from(format!("boot/live-{name}")),
        offer_generation: OfferGeneration(1),
        profile: HostProfileId::from("proof/live-conversation-host@1"),
        bases: vec![],
        resources: vec![],
        capabilities: definitions
            .iter()
            .map(|definition| synthetic_offer(definition, name))
            .collect(),
        planner_capabilities: vec![],
    }
}

fn proof_line(
    source: &HostAdvertisement,
    sink: &HostAdvertisement,
    suffix: &str,
) -> conduit_core::LineOffer {
    let mut line = conduit_signal_conformance::distributed_websocket_line_offer();
    line.line_id = LineId::from(format!("live-conversation/{suffix}"));
    line.binding.binding_id = LinkBindingId::from(format!("live-conversation/{suffix}/binding"));
    line.binding.source.host_id = source.host_id.clone();
    line.binding.source.boot_id = source.boot_id.clone();
    line.binding.source.endpoint_id = LinkEndpointId::from(format!("{suffix}/egress"));
    line.binding.sink.host_id = sink.host_id.clone();
    line.binding.sink.boot_id = sink.boot_id.clone();
    line.binding.sink.endpoint_id = LinkEndpointId::from(format!("{suffix}/ingress"));
    line.binding.limits.maximum_in_flight_items = 32;
    line.binding.limits.maximum_payload_bytes = 262_144;
    line.binding.limits.maximum_buffered_bytes = 262_144;
    line.binding.limits.maximum_frame_bytes = 262_144;
    line.availability.line_id = line.line_id.clone();
    line.availability.binding_id = line.binding.binding_id.clone();
    line.availability.sign_id = SignId::from(format!("live-conversation/{suffix}/ready"));
    line
}

#[test]
fn unchanged_live_conversation_source_plans_across_compatible_hosts() {
    let source = include_str!("../../../plots/live-conversation/main.conduit");
    let (startup, profile) = catalogs();
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let authored =
        expand_canonical_plot_for_authoring(&checked, "live-conversation", &profile).unwrap();
    let definitions = authored
        .expanded
        .gears
        .iter()
        .map(|gear| profile.canonical_kind(&gear.kind_id).unwrap())
        .collect::<Vec<_>>();
    let input = proof_host("input", &definitions);
    let response = proof_host("response", &definitions);
    let hosts = [input.clone(), response.clone()];
    let placements = PlacementChoices {
        by_gear: authored
            .expanded
            .gears
            .iter()
            .enumerate()
            .map(|(index, gear)| {
                let host = if index < 4 { &input } else { &response };
                let capability = host
                    .capabilities
                    .iter()
                    .find(|offer| offer.checked_front() == gear.checked_front())
                    .unwrap();
                (
                    gear.gear_id.clone(),
                    PlacementChoice {
                        host_id: host.host_id.clone(),
                        capability_id: capability.capability_id.clone(),
                    },
                )
            })
            .collect(),
    };
    let lines = [
        proof_line(&input, &response, "input-to-response"),
        proof_line(&response, &input, "response-to-input"),
    ];
    let plan = conduit_planner::plan_expanded_canonical_with_options(
        &authored.expanded,
        &hosts,
        &placements,
        &[
            BaseImplementationId::from("conduit.base/local@1"),
            BaseImplementationId::from("conduit.base/websocket-rfc6455@1"),
        ],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 32,
            connection_byte_capacity: 262_144,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &lines,
        },
    )
    .unwrap();

    assert_eq!(plan.checked_plot_id, authored.expanded.checked_plot_id);
    assert_eq!(plan.fragments.len(), 2);
    assert!(plan.fragments.iter().any(|fragment| fragment
        .connections
        .iter()
        .any(|connection| connection.selected_line.is_some())));
}

#[test]
fn spoken_live_conversation_wraps_the_unchanged_pipeline_with_portable_audio_edges() {
    let source = include_str!("../../../plots/live-conversation/main.conduit");
    let (startup, profile) = catalogs();
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let authored =
        expand_canonical_plot_for_authoring(&checked, "spoken-live-conversation", &profile)
            .unwrap();
    let kinds = authored
        .expanded
        .gears
        .iter()
        .map(|gear| gear.kind_id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        kinds
            .iter()
            .filter(|kind| **kind == conduit_semantic_catalog::AUDIO_CAPTURE_PUSH_TO_TALK_KIND)
            .count(),
        1
    );
    assert_eq!(
        kinds
            .iter()
            .filter(|kind| **kind == conduit_tongues::STREAMING_SPEECH_RECOGNIZE_KIND)
            .count(),
        1
    );
    assert_eq!(
        kinds
            .iter()
            .filter(|kind| **kind == conduit_tongues::SPEECH_SYNTHESIZE_STREAM_KIND)
            .count(),
        1
    );
    assert_eq!(
        kinds
            .iter()
            .filter(|kind| **kind == conduit_semantic_catalog::AUDIO_PLAY_KIND)
            .count(),
        1
    );
}

#[test]
fn repeated_conversation_projects_turn_boundaries_on_the_same_chat_face() {
    let (startup, profile) = catalogs();
    let source = include_str!("../../../plots/live-conversation/main.conduit");
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let authored =
        expand_canonical_plot_for_authoring(&checked, "microphone-chat-face", &profile).unwrap();
    let kinds = authored
        .expanded
        .gears
        .iter()
        .map(|gear| gear.kind_id.as_str())
        .collect::<Vec<_>>();
    for expected in [
        conduit_semantic_catalog::MICROPHONE_PCM_SOURCE_KIND,
        conduit_tongues::STREAMING_SPEECH_RECOGNIZE_KIND,
        conduit_tongues::COMMIT_RECOGNIZED_TURN_KIND,
        conduit_ai::LLM_STREAM_GENERATE_TURNS_KIND,
        conduit_tongues::SPEECH_COMMIT_TURNS_KIND,
        conduit_chat::COMMITTED_CHAT_TURNS_FACE_KIND,
    ] {
        assert!(
            kinds.contains(&expected),
            "repeated conversation omitted {expected}"
        );
    }
    assert_eq!(
        authored.front.outputs()[0].temporal,
        PortTemporal::Flow { closes: true }
    );
}

#[test]
fn resident_chat_routes_its_committed_face_to_owner_publication() {
    let source = include_str!("../../../plots/live-conversation/main.conduit");
    let (startup, profile) = catalogs();
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let plot =
        expand_canonical_plot_for_authoring(&checked, "resident-chat-turns", &profile).unwrap();
    assert!(plot.front.outputs().is_empty());
    assert!(plot.expanded.gears.iter().any(|gear| {
        gear.kind_id.as_str() == conduit_chat::RESIDENT_CHAT_FACE_PUBLICATION_KIND
    }));
    let unnamed = source.replace(
        r#"face/publish-resident-chat("Chat")"#,
        "face/publish-resident-chat",
    );
    assert_ne!(unnamed, source);
    assert!(check_syntax_document(&parse_syntax_document(&unnamed), &startup).is_err());
    let publication = conduit_chat::resident_chat_face_publication_contract();
    assert_eq!(
        publication.inputs[0].value_kind.as_str(),
        conduit_face::FACE_VALUE_KIND
    );
    assert_eq!(
        publication.inputs[0].temporal,
        PortTemporal::Flow { closes: true }
    );
    assert_eq!(
        publication.limits.max_queue_bytes,
        conduit_chat::MAXIMUM_COMMITTED_CHAT_FACE_BYTES
    );
}

#[test]
fn resident_chat_accepts_an_authored_instruction_without_rewiring_the_stream() {
    let source = include_str!("../../../plots/live-conversation/main.conduit");
    let (startup, profile) = catalogs();
    let changed = source.replace(
        "conversation: chat-turn-stream\n",
        "conversation: chat-turn-stream(\"Answer in one sentence.\")\n",
    );
    let expand = |text: &str| {
        let checked = check_syntax_document(&parse_syntax_document(text), &startup).unwrap();
        expand_canonical_plot_for_authoring(&checked, "resident-chat-turns", &profile)
            .unwrap()
            .expanded
    };
    let original = expand(source);
    let revised = expand(&changed);
    assert_eq!(original.connections, revised.connections);
    assert_ne!(original.expanded_plot_id, revised.expanded_plot_id);
    let prompt = revised
        .gears
        .iter()
        .find(|gear| gear.kind_id.as_str() == conduit_chat::BODY_CHAT_TURN_PROMPT_KIND)
        .unwrap();
    assert!(prompt
        .configuration
        .iter()
        .any(|entry| entry.key == "instruction"
            && entry.value
                == conduit_core::ConfigurationValue::Text("Answer in one sentence.".into())));
}

#[test]
fn resident_chat_sizes_each_payload_from_the_checked_endpoints() {
    let (startup, profile) = catalogs();
    let source = include_str!("../../../plots/live-conversation/main.conduit");
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let plot =
        expand_canonical_plot_for_authoring(&checked, "resident-chat-turns", &profile).unwrap();
    let queues = conduit_std_host::body_execution::resident_chat_queue_limits(&plot);
    assert_eq!(queues.connections.len(), plot.expanded.connections.len());
    assert_eq!(queues.boundaries.len(), 1);
    assert_eq!(
        queues.boundaries.values().next().unwrap().byte_capacity,
        conduit_tongues::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES as u32
    );
    for cord in &plot.expanded.connections {
        let expected = match cord.value_kind.as_str() {
            conduit_body::BODY_CONVERSATION_CONTEXT_VALUE_KIND => {
                conduit_chat::MAXIMUM_BODY_CHAT_CONTEXT_BYTES as u32
            }
            conduit_tongues::CHAT_MESSAGE_VALUE_KIND => {
                conduit_tongues::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES as u32
            }
            conduit_ai::GENERATION_REQUEST_VALUE_KIND => {
                conduit_chat::MAXIMUM_BODY_CHAT_PROMPT_BYTES as u32
            }
            conduit_ai::GENERATED_TURN_EVENT_VALUE_KIND => {
                conduit_ai::MAXIMUM_GENERATED_TURN_EVENT_BYTES as u32
            }
            conduit_tongues::COMMITTED_TURN_SPEECH_VALUE_KIND => {
                conduit_tongues::MAXIMUM_COMMITTED_TURN_SPEECH_BYTES as u32
            }
            conduit_ai::TEXT_VALUE_KIND => conduit_ai::MAXIMUM_GENERATED_TURN_TEXT_BYTES as u32,
            conduit_face::FACE_VALUE_KIND => conduit_chat::MAXIMUM_COMMITTED_CHAT_FACE_BYTES,
            other => panic!("unexpected carrier {other}"),
        };
        let queue = &queues.connections[&(
            cord.source_gear_id.clone(),
            cord.source_port_id.clone(),
            cord.sink_gear_id.clone(),
            cord.sink_port_id.clone(),
        )];
        assert_eq!(queue.item_capacity, 1);
        assert_eq!(queue.byte_capacity, expected, "{:?}", cord.value_kind);
    }
}
