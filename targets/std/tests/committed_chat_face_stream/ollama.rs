//! One live admitted model request through the shared Chat Face and spoken Mask.
use super::*;

#[path = "repeated_face.rs"]
mod repeated_face;
use conduit_ai::LocalModelKindProfile;
use conduit_std_host::hosted_local_model::{sample_ollama_runtime, OllamaDiscovery};

const MODEL_PUBLICATION: &str = r#"
plot live-model-publication (
    >> human: ChatMessage...|
    face: Face...| >>
) {
    publication: publication
    model: llm/generate-stream(maximum-input-bytes = 4096, maximum-context-items = 1, maximum-output-bytes = 2560, maximum-work-units = 4096, maximum-history-items = 0)
    project: llm/generated-chunk-to-text

    human >> publication.human
    publication.request >> model.request
    model.result >> project.chunk
    project.text >> publication.generated
    publication.face >> face
}
"#;

#[test]
#[ignore = "requires an already installed Ollama model and selected eSpeak installation"]
fn live_ollama_commits_pete_name_through_the_shared_face_and_spoken_mask() {
    let endpoint = std::env::var("CONDUIT_PROOF_OLLAMA").expect("select Ollama endpoint");
    let model = std::env::var("CONDUIT_PROOF_OLLAMA_MODEL").expect("select installed model");
    let memory_mib = std::env::var("CONDUIT_PROOF_OLLAMA_MEMORY_MIB")
        .expect("declare model memory admission")
        .parse()
        .unwrap();
    let discovery = OllamaDiscovery::discover_at(&endpoint, &model).unwrap();
    let provider_model = discovery.model_name.clone();
    let artifact_identity = discovery.model_content_identity.clone();
    let adapter = discovery
        .initialize(memory_mib, vec![LocalModelKindProfile::StreamGenerate])
        .unwrap();
    let config = StdHostConfig {
        host_id: "proof/live-ollama-chat-face".into(),
        boot_id: "proof/live-ollama-chat-face-boot".into(),
        offer_generation: OfferGeneration(1),
    };
    let mut host =
        StdHost::new_with_local_model(config, StdHostComposition::minimal(), Box::new(adapter))
            .unwrap();
    let mut context = common_episode_loop::context();
    context.display_name = "Pete Oakesworth".into();
    host.install_body_conversation_context(&context).unwrap();

    let (mut startup, mut profile) = publication_catalogs();
    conduit_ai::install_llm_semantic_catalog(&mut startup, &mut profile).unwrap();
    conduit_ai::install_model_text_catalog(&mut startup, &mut profile).unwrap();
    let source = [SOURCE, MODEL_PUBLICATION].concat();
    let checked = check_syntax_document(&parse_syntax_document(&source), &startup).unwrap();
    let plot =
        expand_canonical_plot_for_authoring(&checked, "live-model-publication", &profile).unwrap();
    let hosts = [host.advertisement().clone()];
    let placements = default_expanded_placements(&plot.expanded, &hosts).unwrap();
    let plan = plan_face(&plot, &hosts, &placements);
    let fragment = plan.fragments[0].clone();
    let control = RunControl::default();
    let ingress = BodyLiveForeQueue::for_local_unseeded_flow_fragment(
        &fragment,
        "human",
        control.clone(),
        1,
        1,
    )
    .unwrap();
    let message =
        conduit_tongues::encode_committed_user_message(&conduit_tongues::CommittedUserMessage {
            turn_identity: HUMAN_TURN.into(),
            role: "user".into(),
            source: "committed-external-speech".into(),
            text: "What is your full name? Answer with just your full name in one short sentence."
                .into(),
        })
        .unwrap();
    assert_eq!(
        ingress.submit(&message).unwrap(),
        BodyLiveForeAdmission::Accepted { sequence: 0 }
    );
    ingress.close().unwrap();
    let artifacts = tempfile::tempdir().unwrap();
    let mut reader = LiveReply {
        context,
        control: &control,
        speech: SpokenProof::new(selected_speech_provider(), artifacts.path()),
        started: Instant::now(),
        words: None,
        saw_close: false,
    };
    std::thread::scope(|scope| {
        let (finished, wait) = std::sync::mpsc::channel();
        let stop = &control;
        scope.spawn(move || {
            if wait.recv_timeout(Duration::from_secs(45)).is_err() {
                let _ = stop
                    .request_stop(RunControlRequestId::new("proof/live-model-timeout").unwrap());
            }
        });
        let result = host.run_external_plot_live_to(
            fragment,
            &ingress,
            &mut reader,
            &mut std::io::sink(),
            &mut NoTimer,
            &control,
        );
        let _ = finished.send(());
        result.unwrap();
    });
    assert!(reader.saw_close, "model reply did not reach normal closure");
    let words = reader
        .words
        .expect("live model must produce an acknowledged reply");
    assert!(words.contains("Pete Oakesworth"), "reply: {words:?}");
    assert_eq!(std::fs::read_dir(artifacts.path()).unwrap().count(), 1);
    let gpu = sample_ollama_runtime(&endpoint, &provider_model, &artifact_identity).unwrap();
    println!("acknowledged reply: {words:?}; Ollama runtime: {gpu:?}");
}

struct LiveReply<'a> {
    context: conduit_body::BodyConversationContext,
    control: &'a RunControl,
    speech: SpokenProof,
    started: Instant,
    words: Option<String>,
    saw_close: bool,
}

impl ExternalForeOutputAdapter for LiveReply<'_> {
    fn deliver(&mut self, delivery: ExternalForeDelivery) -> Result<(), String> {
        if delivery.track != ConnectionTrack::Payload {
            return Ok(());
        }
        let face: Face = serde_json::from_slice(&delivery.bytes).map_err(|why| why.to_string())?;
        assert_eq!(face.basis.body_id.as_ref(), Some(&self.context.body_id));
        assert_eq!(face.basis.wake_id.as_ref(), Some(&self.context.wake_id));
        if face.properties.iter().any(|entry| {
            entry.subject == "chat/history"
                && entry.name == conduit_chat::CHAT_CLOSED_BODY_REPLY_TURN_PROPERTY
                && entry.value == FacePropertyValue::Identity(HUMAN_TURN.into())
        }) {
            assert!(
                self.words.is_some(),
                "model closed without an acknowledged spoken reply"
            );
            self.saw_close = true;
            let _ = self
                .control
                .request_stop(RunControlRequestId::new("proof/live-model-reply-observed")?);
            return Ok(());
        }
        if self.words.is_some() {
            return Ok(());
        }
        let replies = committed_chat_replies(&face).map_err(|why| format!("chat Face: {why:?}"))?;
        if let Some(reply) = replies.first() {
            assert!(face.properties.iter().any(|entry| {
                entry.subject == "chat/reply/1/0"
                    && entry.name == "chat/reply-to-turn"
                    && entry.value == FacePropertyValue::Identity(HUMAN_TURN.into())
            }));
            let bytes = self.speech.produce(
                &face,
                ChatReplyPosition {
                    turn: *reply.turn(),
                    index: *reply.index(),
                },
                reply.text(),
            )?;
            println!(
                "live model to acknowledged WAV: {:.1} ms; {bytes} PCM bytes",
                self.started.elapsed().as_secs_f64() * 1000.0
            );
            self.words = Some(reply.text().clone());
        }
        Ok(())
    }
}

#[test]
#[ignore = "requires an already installed Ollama model"]
fn admitted_live_model_keeps_one_play_open_across_two_streamed_turns() {
    use conduit_ai::{decode_generated_turn_event, GeneratedTurnEvent};
    let endpoint = std::env::var("CONDUIT_PROOF_OLLAMA").expect("select Ollama endpoint");
    let model = std::env::var("CONDUIT_PROOF_OLLAMA_MODEL").expect("select installed model");
    let memory_mib = std::env::var("CONDUIT_PROOF_OLLAMA_MEMORY_MIB")
        .expect("declare model memory admission")
        .parse()
        .unwrap();
    let adapter = OllamaDiscovery::discover_at(&endpoint, &model)
        .unwrap()
        .initialize(memory_mib, vec![LocalModelKindProfile::StreamGenerateTurns])
        .unwrap();
    let mut host = StdHost::new_with_local_model(
        StdHostConfig {
            host_id: "proof/live-ollama-turns".into(),
            boot_id: "proof/live-ollama-turns-boot".into(),
            offer_generation: OfferGeneration(1),
        },
        StdHostComposition::minimal(),
        Box::new(adapter),
    )
    .unwrap();
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    conduit_ai::install_llm_semantic_catalog(&mut startup, &mut profile).unwrap();
    for (name, kind) in [
        (
            "GenerationRequest",
            conduit_ai::GENERATION_REQUEST_VALUE_KIND,
        ),
        ("TurnEvent", conduit_ai::GENERATED_TURN_EVENT_VALUE_KIND),
    ] {
        startup
            .insert_value_kind_alias(name, conduit_core::kind_id(kind))
            .unwrap();
    }
    let source = r#"
plot repeated-requests (
    >> requests: GenerationRequest...|
    events: TurnEvent...| >>
) {
    model: llm/generate-turns(maximum-input-bytes = 4096, maximum-context-items = 1, maximum-output-bytes = 2560, maximum-work-units = 4096, maximum-history-items = 0)
    requests >> model.request
    model.result >> events
}
"#;
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let plot =
        expand_canonical_plot_for_authoring(&checked, "repeated-requests", &profile).unwrap();
    let hosts = [host.advertisement().clone()];
    let placements = default_expanded_placements(&plot.expanded, &hosts).unwrap();
    let limits = [
        (PortDirection::Input, "requests", 4096),
        (
            PortDirection::Output,
            "events",
            conduit_ai::MAXIMUM_GENERATED_TURN_EVENT_BYTES as u32,
        ),
    ]
    .into_iter()
    .map(|(direction, name, byte_capacity)| {
        (
            ForeBoundaryKey {
                direction,
                front_port_id: name.into(),
                track: ConnectionTrack::Payload,
            },
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity,
            },
        )
    })
    .collect();
    let plan = plan_expanded_authoring_with_options(
        &plot,
        &hosts,
        &placements,
        &["conduit.base/local@1".into()],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 4096,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &limits,
    )
    .unwrap();

    #[derive(Default)]
    struct Turns {
        active: String,
        chunks: u64,
        completed: Vec<String>,
    }
    impl ExternalForeOutputAdapter for Turns {
        fn deliver(&mut self, delivery: ExternalForeDelivery) -> Result<(), String> {
            if delivery.track != ConnectionTrack::Payload {
                return Ok(());
            }
            let expected = self.completed.len() as u16 + 1;
            match decode_generated_turn_event(&delivery.bytes)
                .map_err(|error| format!("{error:?}"))?
            {
                GeneratedTurnEvent::Chunk(event) => {
                    assert_eq!(event.turn(), &expected);
                    assert_eq!(*event.delta().sequence(), self.chunks);
                    self.chunks += 1;
                    self.active.push_str(event.delta().text());
                }
                GeneratedTurnEvent::Completed(turn) => {
                    assert_eq!(*turn.turn(), expected);
                    assert!(self.chunks > 0);
                    self.completed.push(std::mem::take(&mut self.active));
                    self.chunks = 0;
                }
            }
            Ok(())
        }
    }
    let prompts = [
        "Repeat exactly the workspace name ALPINE. Give only that word.",
        "Repeat exactly the workspace name MARIGOLD. Give only that word.",
    ]
    .map(|text| ExternalForeInput {
        front_port_id: "requests".into(),
        track: ConnectionTrack::Payload,
        bytes: text.as_bytes().to_vec(),
    });
    let mut turns = Turns::default();
    let report = host
        .run_external_plot_sequence_controlled_to(
            plan.fragments[0].clone(),
            &prompts,
            &mut turns,
            &mut std::io::sink(),
            &mut NoTimer,
            &RunControl::default(),
        )
        .unwrap();
    assert!(matches!(
        report.observations.last().map(|event| &event.kind),
        Some(ObservationKind::PlanTerminal {
            disposition: TerminalDisposition::Completed
        })
    ));
    assert_eq!(turns.completed.len(), 2);
    assert!(
        turns.completed[0].contains("ALPINE"),
        "{:?}",
        turns.completed
    );
    assert!(
        turns.completed[1].contains("MARIGOLD"),
        "{:?}",
        turns.completed
    );
    println!(
        "one admitted model Play completed two turns: {:?}",
        turns.completed
    );
}

fn plan_face(
    plot: &conduit_plot::ExpandedAuthoringPlot,
    hosts: &[conduit_core::HostAdvertisement],
    placements: &conduit_planner::PlacementChoices,
) -> conduit_core::Plan {
    let limits = [
        (PortDirection::Input, "human", 4096),
        (
            PortDirection::Output,
            "face",
            conduit_chat::MAXIMUM_COMMITTED_CHAT_FACE_BYTES,
        ),
    ]
    .into_iter()
    .map(|(direction, name, byte_capacity)| {
        (
            ForeBoundaryKey {
                direction,
                front_port_id: name.into(),
                track: ConnectionTrack::Payload,
            },
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity,
            },
        )
    })
    .collect();
    plan_expanded_authoring_with_options(
        plot,
        hosts,
        placements,
        &["conduit.base/local@1".into()],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 4096,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &limits,
    )
    .unwrap()
}
