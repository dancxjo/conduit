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
use conduit_language::{
    LanguageCoverage, LanguageExternalIdentity, LanguageId, LanguageMappingDeclaration,
    LanguageRequest, LanguageVarietyPolicy,
};
use conduit_planner::{
    default_expanded_placements, plan_expanded_authoring_with_options, ConnectionQueueLimits,
    ForeBoundaryKey, PlanningOptions,
};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ProfileCatalog, StartupCatalog,
};
use conduit_std_host::{
    hosted_speech_synthesis::EspeakDiscovery,
    hosted_wav_artifact::WavArtifactSelection,
    spoken_face_mask::{
        ChatReplyPosition, SpokenBatchDelivery, SpokenFaceRefusal, SpokenFaceSession,
        SpokenTurnOutcome,
    },
    spoken_face_stream_execution::execute_spoken_batch_on_attached_artifact_host,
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

const HUMAN_TURN: &str = "tongues/proof/introduction/turn";

const SOURCE: &str = r#"
plot publication (
    >> human: ChatMessage...|
    >> generated: Text...| <= 1024B
    face: Face...| >>
    request: GenerationRequest...| >>
) {
    context: body/conversation-context
    prompt: body/chat-turn-prompt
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
    publishing_proof(None);
}

#[test]
#[ignore = "requires an explicitly selected installed eSpeak executable, engine and data"]
fn spoken_mask_produces_first_reply_pcm_before_generation_closes() {
    publishing_proof(Some(selected_speech_provider()));
}

fn selected_speech_provider() -> EspeakDiscovery {
    let required = |key| std::path::PathBuf::from(std::env::var_os(key).expect(key));
    EspeakDiscovery::inspect(
        &required("CONDUIT_PROOF_ESPEAK"),
        &required("CONDUIT_PROOF_ESPEAK_DATA"),
        "en-us",
        &[required("CONDUIT_PROOF_ESPEAK_ENGINE")],
    )
    .unwrap()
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
    (startup, profile)
}

fn publishing_proof(discovery: Option<EspeakDiscovery>) {
    let (startup, profile) = publication_catalogs();
    let checked = check_syntax_document(&parse_syntax_document(SOURCE), &startup).unwrap();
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
    let speech = discovery.map(|discovery| SpokenProof::new(discovery, artifacts.path()));
    let mut reader = GatedReply {
        ingress: &ingress,
        first_chunk: None,
        context,
        control: &control,
        segments: Vec::new(),
        saw_request: false,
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
    assert_eq!(
        std::fs::read_dir(artifacts.path()).unwrap().count(),
        if reader.speech.is_some() { 3 } else { 0 }
    );
}

struct GatedReply<'a> {
    ingress: &'a BodyLiveForeQueue,
    first_chunk: Option<Instant>,
    context: conduit_body::BodyConversationContext,
    control: &'a RunControl,
    segments: Vec<String>,
    saw_request: bool,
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
                        "first reply PCM: {} bytes, submitted chunk to completed WAV {:.1} ms, Face to completed WAV {:.1} ms",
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
            if self.segments.len() == 3 {
                // The installed Current context remains live until explicitly stopped.
                let _ = self
                    .control
                    .request_stop(RunControlRequestId::new("proof/chat-face-observed")?);
            }
        }
        Ok(())
    }
}

struct SpokenProof {
    session: Option<SpokenFaceSession>,
    speech_host: StdHost,
    language: LanguageRequest,
}

impl SpokenProof {
    fn new(discovery: EspeakDiscovery, artifacts: &std::path::Path) -> Self {
        use conduit_plot::rust_binding::BoundedSequence;
        let language = LanguageId::new("language/english".into()).unwrap();
        let identity = discovery.provider_identity();
        let mapping = LanguageMappingDeclaration::new(
            LanguageExternalIdentity::new(identity.clone(), "en-us".into()).unwrap(),
            language.clone(),
            None,
        )
        .unwrap();
        let coverage = LanguageCoverage::new(
            identity,
            BoundedSequence::try_from_iter([language.clone()]).unwrap(),
            BoundedSequence::try_from_iter([mapping]).unwrap(),
            "proof/english@1".into(),
            BoundedSequence::try_from_iter([]).unwrap(),
            false,
        )
        .unwrap();
        let config = StdHostConfig {
            host_id: "proof/spoken-chat-mask".into(),
            boot_id: "proof/spoken-chat-mask-boot".into(),
            offer_generation: OfferGeneration(1),
        };
        let artifact = WavArtifactSelection::per_play_root(
            artifacts,
            config.boot_id.clone(),
            config.offer_generation,
        )
        .unwrap();
        let adapter = discovery
            .declare_language_coverage(coverage)
            .unwrap()
            .initialize(
                config.host_id.clone(),
                config.boot_id.clone(),
                config.offer_generation,
                "grant/proof/spoken-chat".into(),
                Duration::from_secs(10),
            )
            .unwrap();
        let mut speech_host =
            StdHost::new_with_composition(config, StdHostComposition::minimal().with_text());
        speech_host
            .attach_espeak_speech_and_wav_artifact(adapter, artifact)
            .unwrap();
        Self {
            session: None,
            speech_host,
            language: LanguageRequest::new(
                language,
                None,
                LanguageVarietyPolicy::LanguageSufficient,
            )
            .unwrap(),
        }
    }

    fn produce(
        &mut self,
        face: &Face,
        position: ChatReplyPosition,
        text: &str,
    ) -> Result<u32, String> {
        let show = face_fixture::available_mask_show(face);
        let session = match &mut self.session {
            Some(session) => {
                session
                    .refresh_silently(face.clone(), show.clone())
                    .map_err(|why| format!("refresh spoken Mask: {why:?}"))?;
                session
            }
            slot @ None => slot.insert(
                SpokenFaceSession::new(face.clone(), show.clone())
                    .map_err(|why| format!("prepare spoken Mask: {why:?}"))?,
            ),
        };
        if position.index > 0 {
            assert_eq!(
                session.begin_body_reply(
                    face,
                    &show,
                    ChatReplyPosition {
                        turn: position.turn,
                        index: position.index - 1,
                    }
                ),
                Err(SpokenFaceRefusal::ChatReplyOutOfOrder)
            );
        }
        session
            .begin_body_reply(face, &show, position)
            .map_err(|why| format!("begin Body reply: {why:?}"))?;
        let batch = session
            .next_batch()
            .map_err(|why| format!("read Body reply: {why:?}"))?
            .ok_or("spoken Mask did not produce a batch")?;
        let [packet] = batch.segments.as_slice() else {
            return Err("expected one exact reply sentence".into());
        };
        assert_eq!(&packet.segment.text, text);
        assert_eq!(packet.chat_reply, Some(position));
        let execution = execute_spoken_batch_on_attached_artifact_host(
            face,
            &show,
            &batch,
            &self.language,
            &RunControl::default(),
            &mut self.speech_host,
        )
        .map_err(|why| format!("produce spoken PCM: {why:?}"))?;
        let pcm_bytes = execution.receipt.pcm_bytes;
        let receipt = session
            .acknowledge_batch(SpokenBatchDelivery::Completed(execution.receipt))
            .map_err(|why| format!("acknowledge spoken PCM: {why:?}"))?
            .ok_or("spoken Mask did not complete the reply segment")?;
        assert_eq!(receipt.chat_reply, Some(position));
        assert_eq!(receipt.outcome, SpokenTurnOutcome::Completed);
        assert_eq!(receipt.produced_pcm_bytes, u64::from(pcm_bytes));
        assert!(pcm_bytes > 0);
        Ok(pcm_bytes)
    }
}

struct NoTimer;
impl TimerAdapter for NoTimer {
    fn wait(&mut self, _: Duration) {
        panic!("unexpected timer in the streaming Chat Face proof");
    }
}
