//! Installed streaming publication of committed Body replies on the shared Face.
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use conduit_chat::committed_chat_replies;
use conduit_core::{
    CancellationReason, ConnectionTrack, ObservationKind, OfferGeneration, PortDirection,
    TerminalDisposition,
};
use conduit_face::{Face, FacePropertyValue};
use conduit_planner::{
    default_expanded_placements, plan_expanded_authoring_with_options, ConnectionQueueLimits,
    ForeBoundaryKey, PlanningOptions,
};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ProfileCatalog, StartupCatalog,
};
use conduit_std_host::{
    hosted_speech_synthesis::EspeakDiscovery, spoken_face_mask::ChatReplyPosition,
    BodyLiveForeAdmission, BodyLiveForeQueue, ExternalForeDelivery, ExternalForeInput,
    ExternalForeOutputAdapter, RunControl, RunControlRequestId, StdHost, StdHostComposition,
    StdHostConfig, TimerAdapter,
};

#[allow(dead_code)]
mod common_episode_loop;
#[path = "../../../semantics/face/tests/common/mod.rs"]
mod face_fixture;
#[path = "committed_chat_face_stream/ollama.rs"]
mod ollama;

#[path = "committed_chat_face_stream/speech.rs"]
mod speech;
use speech::{selected_speech_provider, SpokenProof};

const HUMAN_TURN: &str = "tongues/proof/introduction/turn";

const SOURCE: &str = r#"
plot publication (
    >> human: ChatMessage...|
    >> generated: Text...| <= 1024B
    face: Face...| >>
    request: GenerationRequest...| <= 4KiB >>
) {
    context: body/conversation-context
    prompt: body/chat-turn-prompt(instruction = "Use the reviewed conversation instructions.")
    commit: speech/commit-generated-text
    chat: chat/committed-reply-face

    context.context >> chat.context
    context.context >> prompt.context
    human >> prompt.message
    prompt.human-message >> chat.human
    prompt.request >> request
    generated >> commit.generated
    commit.segments >> chat.reply
    chat.face >> face
}
"#;

#[test]
fn committed_chat_face_publishes_prefix_before_generation_closes() {
    publishing_proof(None, false);
}

#[test]
#[ignore = "requires an explicitly selected installed eSpeak executable, engine and data"]
fn spoken_mask_produces_first_reply_pcm_before_generation_closes() {
    publishing_proof(Some(selected_speech_provider()), false);
}

#[test]
#[ignore = "requires explicitly selected eSpeak installation and physical ALSA speaker"]
fn spoken_mask_drains_all_three_reply_segments_on_selected_speaker() {
    publishing_proof(Some(selected_speech_provider()), true);
}

fn publication_catalogs() -> (StartupCatalog, ProfileCatalog) {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    conduit_text::install_text_catalogs(&mut startup, &mut profile).unwrap();
    conduit_face::install_mask_plot_value_aliases(&mut startup).unwrap();
    startup
        .insert_value_kind_alias(
            "GenerationRequest",
            conduit_core::kind_id(conduit_ai::GENERATION_REQUEST_VALUE_KIND),
        )
        .unwrap();
    conduit_tongues::install_speech_recognition_catalog(&mut startup, &mut profile).unwrap();
    conduit_tongues::install_speech_commit_catalog(&mut startup, &mut profile).unwrap();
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
    (startup, profile)
}

const DEFAULT_INSTRUCTION: &str = "Use the reviewed conversation instructions.";

#[test]
fn changing_only_the_authored_instruction_changes_the_emitted_model_request() {
    let changed = "Ask one clarifying question when evidence is missing.";
    let source = SOURCE.replace(DEFAULT_INSTRUCTION, changed);
    assert_ne!(source, SOURCE);
    run_publication(SOURCE, DEFAULT_INSTRUCTION, None, false);
    run_publication(&source, changed, None, false);
}

fn publishing_proof(discovery: Option<EspeakDiscovery>, speaker: bool) {
    run_publication(SOURCE, DEFAULT_INSTRUCTION, discovery, speaker);
}

fn run_publication(
    source: &str,
    instruction: &str,
    discovery: Option<EspeakDiscovery>,
    speaker: bool,
) {
    let (startup, profile) = publication_catalogs();
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let plot = expand_canonical_plot_for_authoring(&checked, "publication", &profile).unwrap();
    let base = StdHost::new_with_composition(
        StdHostConfig {
            host_id: "proof/live-chat-face".into(),
            boot_id: "proof/live-chat-face-boot".into(),
            offer_generation: OfferGeneration(1),
        },
        StdHostComposition::minimal(),
    );
    let mut advertisement = base.advertisement().clone();
    advertisement.capabilities.extend([
        conduit_std_offers::generated_speech_commit_offer(),
        conduit_std_offers::committed_chat_face_offer(),
        conduit_std_offers::body_chat_turn_prompt_std_offer(),
    ]);
    advertisement
        .capabilities
        .sort_by(|left, right| left.capability_id.cmp(&right.capability_id));
    let mut host = StdHost::from_advertisement(advertisement).unwrap();
    let context = common_episode_loop::context();
    host.install_body_conversation_context(&context).unwrap();

    let hosts = [host.advertisement().clone()];
    let placements = default_expanded_placements(&plot.expanded, &hosts).unwrap();
    let boundaries = [
        (PortDirection::Input, "human", 4_096),
        (PortDirection::Input, "generated", 1024),
        (PortDirection::Output, "request", 4096),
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
    let plan = plan_expanded_authoring_with_options(
        &plot,
        &hosts,
        &placements,
        &["conduit.base/local@1".into()],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 4_096,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundaries,
    )
    .unwrap();
    let fragment = plan.fragments[0].clone();
    let control = RunControl::default();
    let ingress = BodyLiveForeQueue::for_local_flow_fragment(
        &fragment,
        "generated",
        ExternalForeInput {
            front_port_id: "human".into(),
            track: ConnectionTrack::Payload,
            bytes: conduit_tongues::encode_committed_user_message(
                &conduit_tongues::CommittedUserMessage {
                    turn_identity: HUMAN_TURN.into(),
                    role: "user".into(),
                    source: "committed-external-speech".into(),
                    text: "Introduce yourself.".into(),
                },
            )
            .unwrap(),
        },
        control.clone(),
        1,
        2,
    )
    .unwrap();
    let artifacts = tempfile::tempdir().unwrap();
    let speech = discovery.map(|discovery| {
        if speaker {
            SpokenProof::selected_speaker(discovery)
        } else {
            SpokenProof::new(discovery, artifacts.path())
        }
    });
    let mut reader = GatedReply {
        instruction,
        ingress: &ingress,
        first_chunk: None,
        context,
        control: &control,
        segments: Vec::new(),
        saw_request: false,
        saw_reply_close: false,
        speech,
    };
    std::thread::scope(|scope| {
        let (complete, wait) = std::sync::mpsc::channel();
        let stop = &control;
        scope.spawn(move || {
            if wait.recv_timeout(Duration::from_secs(30)).is_err() {
                let _ = stop
                    .request_stop(RunControlRequestId::new("proof/missing-chat-prefix").unwrap());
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
        let _ = complete.send(());
        let report = result.unwrap();
        assert!(
            matches!(
                report.observations.last().map(|event| &event.kind),
                Some(ObservationKind::PlanTerminal {
                    disposition: TerminalDisposition::Cancelled {
                        reason: CancellationReason::OperatorRequested
                    }
                })
            ),
            "segments={:?}, queue={:?}, observations={:?}",
            reader.segments,
            ingress.status(),
            report
                .observations
                .iter()
                .rev()
                .take(12)
                .map(|event| &event.kind)
                .collect::<Vec<_>>()
        );
    });
    assert_eq!(
        reader.segments,
        [
            "My name is Pete Oakesworth. ",
            "I am listening. ",
            "Ask me another question.",
        ]
    );
    assert!(ingress.status().kernel_closed);
    assert!(reader.saw_request);
    assert!(reader.saw_reply_close);
    assert_eq!(
        std::fs::read_dir(artifacts.path()).unwrap().count(),
        if reader.speech.is_some() && !speaker {
            3
        } else {
            0
        }
    );
}

struct GatedReply<'a> {
    instruction: &'a str,
    ingress: &'a BodyLiveForeQueue,
    first_chunk: Option<Instant>,
    context: conduit_body::BodyConversationContext,
    control: &'a RunControl,
    segments: Vec<String>,
    saw_request: bool,
    saw_reply_close: bool,
    speech: Option<SpokenProof>,
}

impl ExternalForeOutputAdapter for GatedReply<'_> {
    fn deliver(&mut self, delivery: ExternalForeDelivery) -> Result<(), String> {
        if delivery.track != ConnectionTrack::Payload {
            return Ok(());
        }
        if delivery.front_port_id.as_str() == "request" {
            let prompt: serde_json::Value =
                serde_json::from_slice(&delivery.bytes).map_err(|why| why.to_string())?;
            assert_eq!(prompt["source_turn_identity"], HUMAN_TURN);
            assert_eq!(prompt["current_message"], "Introduce yourself.");
            assert_eq!(prompt["instruction"], self.instruction);
            assert!(!self.saw_request);
            self.saw_request = true;
            self.first_chunk = Some(Instant::now());
            assert_eq!(
                self.ingress.submit(b"My name is Pete Oakesworth. I am")?,
                BodyLiveForeAdmission::Accepted { sequence: 0 },
            );
            return Ok(());
        }
        let face_arrived = Instant::now();
        let face: Face = serde_json::from_slice(&delivery.bytes).map_err(|why| why.to_string())?;
        assert_eq!(face.basis.body_id.as_ref(), Some(&self.context.body_id));
        assert_eq!(face.basis.wake_id.as_ref(), Some(&self.context.wake_id));
        assert!(face.properties.iter().any(|property| {
            property.subject == "chat/message/0"
                && property.name == "chat/committed-human-turn"
                && property.value == FacePropertyValue::Identity(HUMAN_TURN.into())
        }));
        let reply = committed_chat_replies(&face).map_err(|why| format!("reply: {why:?}"))?;
        if face.properties.iter().any(|property| {
            property.subject == "chat/history"
                && property.name == conduit_chat::CHAT_CLOSED_BODY_REPLY_TURN_PROPERTY
                && property.value == FacePropertyValue::Identity(HUMAN_TURN.into())
        }) {
            assert_eq!(self.segments.len(), 3);
            assert_eq!(reply.len(), self.segments.len());
            assert!(!self.saw_reply_close);
            self.saw_reply_close = true;
            let _ = self
                .control
                .request_stop(RunControlRequestId::new("proof/chat-face-observed")?);
            return Ok(());
        }
        if let Some(latest) = reply.last() {
            assert!(face.properties.iter().any(|property| {
                property.subject == format!("chat/reply/1/{}", latest.index())
                    && property.name == "chat/reply-to-turn"
                    && property.value == FacePropertyValue::Identity(HUMAN_TURN.into())
            }));
            assert_eq!(*latest.turn(), 1);
            assert_eq!(usize::from(*latest.index()), self.segments.len());
            let position = ChatReplyPosition {
                turn: *latest.turn(),
                index: *latest.index(),
            };
            if let Some(speech) = &mut self.speech {
                assert!(position.index != 0 || !self.ingress.status().close_requested);
                let pcm_bytes = speech.produce(&face, position, latest.text())?;
                let face_to_pcm = face_arrived.elapsed();
                if position.index == 0 {
                    let submitted = self.first_chunk.expect("first chunk was submitted");
                    println!(
                        "first reply PCM: {} bytes, submitted chunk to output acknowledgement {:.1} ms, Face to output acknowledgement {:.1} ms",
                        pcm_bytes,
                        submitted.elapsed().as_secs_f64() * 1000.0,
                        face_to_pcm.as_secs_f64() * 1000.0,
                    );
                }
            }
            if position.index == 0 {
                assert!(!self.ingress.status().close_requested);
                assert_eq!(
                    self.ingress
                        .submit(b" listening. Ask me another question.")?,
                    BodyLiveForeAdmission::Accepted { sequence: 1 },
                );
                self.ingress.close()?;
            }
            self.segments.push(latest.text().clone());
        }
        Ok(())
    }
}

struct NoTimer;
impl TimerAdapter for NoTimer {
    fn wait(&mut self, _: Duration) {
        panic!("unexpected timer in the streaming Chat Face proof");
    }
}
