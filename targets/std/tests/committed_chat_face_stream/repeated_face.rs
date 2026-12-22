//! Bounded requests admitted in sequence against one live Chat Face.
use super::*;
use std::sync::mpsc::{self, SyncSender};

#[path = "recognized_input.rs"]
mod recognized_input;
#[path = "room.rs"]
mod room;
#[path = "room_encounter.rs"]
mod room_encounter;

#[test]
#[ignore = "requires two selected microphone intervals, Whisper, Ollama and an external acoustic observer"]
fn microphone_intervals_reach_two_committed_spoken_replies() {
    run_face(
        false,
        false,
        "",
        Some(room::Room::connect(room::Source::Regression)),
    );
}

#[test]
#[ignore = "requires four acoustic cues, Motherbrain capture, Whisper, Ollama and Ryan"]
fn context_microphone_reaches_four_committed_spoken_replies() {
    run_face(
        false,
        false,
        "",
        Some(room::Room::connect(room::Source::ContextTrial)),
    );
}

#[test]
#[ignore = "requires an opted-in participant at Motherbrain and the acoustic observer"]
fn participant_microphone_reaches_committed_spoken_replies() {
    run_face(
        false,
        false,
        "",
        Some(room::Room::connect(room::Source::Participant)),
    );
}

#[test]
#[ignore = "requires an installed Ollama model and selected eSpeak installation"]
fn live_mask_acknowledges_two_replies_in_one_wake() {
    run_repeated_face(false, false, NAME_QUESTION);
}

#[test]
#[ignore = "requires an installed Ollama model, eSpeak installation, and selected ALSA speaker"]
fn live_mask_plays_two_replies_on_selected_speaker_in_one_wake() {
    run_repeated_face(true, false, NAME_QUESTION);
}

#[test]
#[ignore = "requires an installed Ollama model and selected eSpeak installation"]
fn graphical_follow_up_reuses_the_same_conversation_play() {
    run_repeated_face(false, true, NAME_QUESTION);
}

const NAME_QUESTION: &str = "What is your full name? Answer with just your full name.";
const THREE_SENTENCES: [&str; 3] = [
    "My name is Pete Oakesworth.",
    "I can answer questions.",
    "We are having a conversation.",
];

#[test]
#[ignore = "requires an installed Ollama model, eSpeak installation, and selected ALSA speaker"]
fn live_mask_plays_three_sentences_and_a_follow_up_on_the_selected_speaker() {
    let question = format!(
        "Repeat exactly these three sentences: {}",
        THREE_SENTENCES.join(" ")
    );
    let acknowledged = run_repeated_face(true, false, &question);
    let spoken: Vec<_> = acknowledged
        .iter()
        .filter(|(position, _)| position.turn == 1)
        .map(|(_, text)| text.trim())
        .collect();
    assert_eq!(spoken, THREE_SENTENCES);
}

fn run_repeated_face(
    speaker: bool,
    graphical_follow_up: bool,
    first_question: &str,
) -> Vec<(ChatReplyPosition, String)> {
    run_face(speaker, graphical_follow_up, first_question, None)
}
fn run_face(
    speaker: bool,
    graphical_follow_up: bool,
    first_question: &str,
    room: Option<room::Room>,
) -> Vec<(ChatReplyPosition, String)> {
    let acoustic = room.is_some();
    let turns = room.as_ref().map_or(2, room::Room::turns);
    let segments = usize::from(turns) * conduit_tongues::MAXIMUM_COMMITTED_SEGMENTS;
    let mut room = room;
    let mut external = room.as_ref().map(|r| r.stream.try_clone().unwrap());
    let (drained, drains) = mpsc::sync_channel(segments);
    let first_capture = room.as_mut().map(room::Room::address);
    let endpoint = std::env::var("CONDUIT_PROOF_OLLAMA").unwrap();
    let model = std::env::var("CONDUIT_PROOF_OLLAMA_MODEL").unwrap();
    let memory_mib = std::env::var("CONDUIT_PROOF_OLLAMA_MEMORY_MIB")
        .unwrap()
        .parse()
        .unwrap();
    let adapter = OllamaDiscovery::discover_at(&endpoint, &model)
        .unwrap()
        .initialize(memory_mib, vec![LocalModelKindProfile::StreamGenerateTurns])
        .unwrap();
    let mut host = StdHost::new_with_local_model(
        StdHostConfig {
            host_id: "proof/repeated-chat-face".into(),
            boot_id: "proof/repeated-chat-face-boot".into(),
            offer_generation: OfferGeneration(1),
        },
        StdHostComposition::minimal(),
        Box::new(adapter),
    )
    .unwrap();
    let mut context = common_episode_loop::context();
    context.display_name = "Pete Oakesworth".into();
    host.install_body_conversation_context(&context).unwrap();

    let (mut startup, mut profile) = publication_catalogs();
    conduit_ai::install_llm_semantic_catalog(&mut startup, &mut profile).unwrap();
    conduit_ai::install_model_text_catalog(&mut startup, &mut profile).unwrap();
    conduit_tongues::install_speech_synthesis_catalog(&mut startup, &mut profile).unwrap();
    conduit_semantic_catalog::install_audio_play_catalog(&mut startup, &mut profile).unwrap();
    conduit_semantic_catalog::install_microphone_pcm_catalogs(&mut startup, &mut profile).unwrap();
    conduit_semantic_catalog::install_audio_capture_push_to_talk_catalog(
        &mut startup,
        &mut profile,
    )
    .unwrap();
    let source = include_str!("../../../../plots/live-conversation/main.conduit");
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let plot = expand_canonical_plot_for_authoring(&checked, "chat-turn-stream", &profile).unwrap();
    let hosts = [host.advertisement().clone()];
    let placements = default_expanded_placements(&plot.expanded, &hosts).unwrap();
    let fragment = plan_face(&plot, &hosts, &placements).fragments.remove(0);
    let control = RunControl::default();
    let ingress = BodyLiveForeQueue::for_local_unseeded_flow_fragment(
        &fragment,
        "human",
        control.clone(),
        1,
        turns,
    )
    .unwrap();
    let artifacts = tempfile::tempdir().unwrap();
    // Admit storage for every segment in the selected turn budget.
    let (speech, pending) = mpsc::sync_channel::<SpeechWork>(segments);
    let reader = Replies {
        encounter: acoustic.then(|| room_encounter::Encounter::prepare(&context.display_name)),
        context,
        ingress: &ingress,
        control: &control,
        speech: Some(speech),
        text: vec![String::new(); usize::from(turns)],
        last: None,
        closed: 0,
        current: None,
        graphical_follow_up,
        first_question,
        room,
        drains,
        first_capture,
        started: Instant::now(),
    };
    let (text, acknowledged) = std::thread::scope(|scope| {
        let mut reader = reader;
        let artifact_path = artifacts.path();
        // Reserve one successor slot before writing. Only the drain reader
        // releases credit, and only after checking the preceding position.
        let (staged, incoming) = mpsc::sync_channel(1);
        let mut writer = external.as_ref().map(|s| s.try_clone().unwrap());
        let sender = scope.spawn(move || -> Result<(), String> {
            for work in pending {
                if let Some(stream) = writer.as_mut() {
                    use std::io::Write;
                    let frame = room::segment(&work.face, work.position, &work.text)?;
                    staged.send(work).map_err(|_| "drain reader closed")?;
                    stream.write_all(&frame).map_err(|e| e.to_string())?;
                } else {
                    staged.send(work).map_err(|_| "speaker closed")?;
                }
            }
            Ok(())
        });
        let playback = scope.spawn(move || -> Result<Vec<(ChatReplyPosition, String)>, String> {
            let mut mask = (!acoustic).then(|| {
                let provider = selected_speech_provider();
                if speaker {
                    SpokenProof::selected_speaker(provider)
                } else {
                    SpokenProof::new(provider, artifact_path)
                }
            });
            let mut acknowledged = Vec::with_capacity(segments);
            for reply in incoming {
                let SpeechWork { face, position, text, submitted, committed } = reply;
                let bytes = if let Some(stream) = external.as_mut() {
                    room::drain(stream, position)?
                } else {
                    mask.as_mut().unwrap().produce(&face, position, &text)?
                };
                println!(
                    "turn {} segment {} committed after {:.1} ms, acknowledged after {:.1} ms ({bytes} PCM bytes)",
                    position.turn,
                    position.index,
                    committed.duration_since(submitted).as_secs_f64() * 1000.0,
                    submitted.elapsed().as_secs_f64() * 1000.0
                );
                if acoustic {
                    drained.try_send(position).map_err(|_| "drain channel unavailable")?;
                }
                acknowledged.push((position, text));
            }
            Ok(acknowledged)
        });
        let (finished, wait) = mpsc::channel();
        let stop = &control;
        scope.spawn(move || {
            if wait
                .recv_timeout(Duration::from_secs(if acoustic { 70 } else { 45 }))
                .is_err()
            {
                let _ = stop
                    .request_stop(RunControlRequestId::new("proof/repeated-face-timeout").unwrap());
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
        drop(reader.speech.take());
        let report = result.unwrap();
        assert_eq!(
            reader.closed,
            reader.text.len(),
            "observed {:?}; queue {:?}; last signs {:?}",
            reader.text.iter().map(String::len).collect::<Vec<_>>(),
            ingress.status(),
            report
                .observations
                .iter()
                .rev()
                .take(12)
                .map(|event| &event.kind)
                .collect::<Vec<_>>()
        );
        sender.join().unwrap().unwrap();
        let acknowledged = playback.join().unwrap().unwrap();
        for (index, expected) in reader.text.iter().enumerate() {
            let actual: String = acknowledged
                .iter()
                .filter(|(position, _)| position.turn as usize == index + 1)
                .map(|(_, text)| text.as_str())
                .collect();
            assert_eq!(&actual, expected);
        }
        let readings = reader.room.as_ref().map_or(0, |r| r.readings);
        assert_eq!(reader.closed + readings, usize::from(turns));
        assert!(acknowledged.len() >= reader.closed);
        (reader.text, acknowledged)
    });
    if acoustic {
        return acknowledged;
    }
    assert!(text[0].contains("Pete Oakesworth"), "{:?}", text);
    let follow_up = text[1].to_lowercase();
    assert!(
        follow_up.contains("awake")
            && !follow_up.contains("not awake")
            && !follow_up.contains("pete oakesworth"),
        "{:?}",
        text
    );
    println!("same-Wake acknowledged speech: {:?}", text);
    acknowledged
}

struct SpeechWork {
    face: Face,
    position: ChatReplyPosition,
    text: String,
    submitted: Instant,
    committed: Instant,
}

struct Replies<'a> {
    encounter: Option<room_encounter::Encounter>,
    context: conduit_body::BodyConversationContext,
    ingress: &'a BodyLiveForeQueue,
    control: &'a RunControl,
    speech: Option<SyncSender<SpeechWork>>,
    text: Vec<String>,
    last: Option<ChatReplyPosition>,
    closed: usize,
    current: Option<String>,
    graphical_follow_up: bool,
    first_question: &'a str,
    room: Option<room::Room>,
    drains: mpsc::Receiver<ChatReplyPosition>,
    first_capture: Option<room::Capture>,
    started: Instant,
}

impl ExternalForeOutputAdapter for Replies<'_> {
    fn deliver(&mut self, _: ExternalForeDelivery) -> Result<(), String> {
        Err("the Chat Mask requires committed Face evidence".into())
    }

    fn deliver_committed(
        &mut self,
        committed: conduit_std_host::CommittedForeValue<'_>,
        delivery: ExternalForeDelivery,
    ) -> Result<(), String> {
        if delivery.track != ConnectionTrack::Payload {
            return Ok(());
        }
        assert_eq!(committed.bytes(), delivery.bytes.as_slice());
        let face: Face =
            serde_json::from_slice(committed.bytes()).map_err(|why| why.to_string())?;
        assert_eq!(face.basis.body_id.as_ref(), Some(&self.context.body_id));
        assert_eq!(face.basis.wake_id.as_ref(), Some(&self.context.wake_id));
        if self.current.is_none() {
            if self.room.is_none() {
                use conduit_std_host::spoken_face_mask::{ReaderCommand, SpokenFaceSession};
                let show = face_fixture::available_mask_show(&face);
                let mut reader = SpokenFaceSession::new(face.clone(), show.clone()).unwrap();
                reader
                    .command(&face, &show, ReaderCommand::ReadBodyName, 0)
                    .unwrap();
                assert_eq!(
                    reader.next_segment().unwrap().unwrap().segment.text,
                    "My name is Pete Oakesworth."
                );
            }
            let mut capture = self.first_capture.take();
            loop {
                self.started = Instant::now();
                self.current = recognized_input::submit_question(
                    &committed,
                    &face,
                    self.ingress,
                    self.first_question,
                    0,
                    capture.as_ref().map(|c| {
                        (
                            c,
                            self.encounter.as_mut().unwrap(),
                            self.room.as_mut().unwrap(),
                        )
                    }),
                )?;
                if self.current.is_some() {
                    break;
                }
                self.text
                    .pop()
                    .ok_or("reading exceeded selected turn budget")?;
                capture = Some(self.room.as_mut().unwrap().follow_up(
                    self.encounter.as_mut().unwrap(),
                    &committed.scope().play.active_play_id,
                ));
            }
            if self.text.len() == 1 {
                self.ingress.close()?;
            }
            return Ok(());
        }
        let replies = committed_chat_replies(&face).map_err(|why| format!("chat Face: {why:?}"))?;
        for reply in replies {
            let position = ChatReplyPosition {
                turn: *reply.turn(),
                index: *reply.index(),
            };
            if self
                .last
                .is_some_and(|last| (last.turn, last.index) >= (position.turn, position.index))
            {
                continue;
            }
            assert_eq!(position.turn as usize, self.closed + 1);
            self.speech
                .as_ref()
                .ok_or("proof speech queue is closed")?
                .try_send(SpeechWork {
                    face: face.clone(),
                    position,
                    text: reply.text().clone(),
                    submitted: self.started,
                    committed: Instant::now(),
                })
                .map_err(|why| format!("proof speech queue: {why}"))?;
            self.text[self.closed].push_str(reply.text());
            self.last = Some(position);
        }
        let id = self.current.as_deref().ok_or("missing active Chat turn")?;
        if face.properties.iter().any(|entry| {
            entry.subject == "chat/history"
                && entry.name == conduit_chat::CHAT_CLOSED_BODY_REPLY_TURN_PROPERTY
                && entry.value == FacePropertyValue::Identity(id.into())
        }) {
            assert!(!self.text[self.closed].is_empty());
            self.closed += 1;
            if self.closed < self.text.len() {
                // This bounded fixture holds the current commit callback while
                // the external observer drains. Never retain or replay its authority.
                let next_capture = if let Some(room) = self.room.as_mut() {
                    let deadline = Instant::now() + Duration::from_secs(20);
                    loop {
                        let left = deadline.saturating_duration_since(Instant::now());
                        let position = self
                            .drains
                            .recv_timeout(left)
                            .map_err(|_| "missing drain")?;
                        if Some(position) == self.last {
                            break;
                        }
                    }
                    Some(room.follow_up(
                        self.encounter.as_mut().unwrap(),
                        &committed.scope().play.active_play_id,
                    ))
                } else {
                    None
                };
                self.started = Instant::now();
                const QUESTION: &str = "Are you awake? Answer in one short sentence.";
                let next = if self.graphical_follow_up {
                    submit_graphical_follow_up(&committed, &face, self.ingress, QUESTION)?
                } else {
                    recognized_input::submit_question(
                        &committed,
                        &face,
                        self.ingress,
                        QUESTION,
                        self.closed as u64,
                        next_capture.as_ref().map(|capture| {
                            (
                                capture,
                                self.encounter.as_mut().expect("physical encounter"),
                                self.room.as_mut().unwrap(),
                            )
                        }),
                    )?
                    .ok_or("unexpected reading after Chat")?
                };
                self.current = Some(next);
                if self.closed + 1 == self.text.len() {
                    self.ingress.close()?;
                }
            } else {
                let _ = self
                    .control
                    .request_stop(RunControlRequestId::new("proof/repeated-face-observed")?);
            }
        }
        Ok(())
    }
}

fn submit_graphical_follow_up(
    committed: &conduit_std_host::CommittedForeValue<'_>,
    face: &Face,
    ingress: &BodyLiveForeQueue,
    text: &str,
) -> Result<String, String> {
    let show = face_fixture::available_mask_show(face);
    let action = conduit_face::FaceInteraction::new(
        face,
        &show,
        conduit_chat::CHAT_SEND_ACTION,
        conduit_chat::CHAT_MESSAGE_TARGET,
        vec![conduit_face::FaceInteractionArgument {
            name: conduit_chat::CHAT_MESSAGE_INPUT.into(),
            value_kind: conduit_face::UTF8_TEXT_VALUE_KIND.into(),
            value: text.as_bytes().to_vec(),
        }],
        1,
    )
    .map_err(|why| format!("prepare graphical Chat action: {why:?}"))?;
    assert_eq!(
        ingress.submit_chat_action(committed, &show, &action)?,
        BodyLiveForeAdmission::Accepted { sequence: 1 }
    );
    Ok(format!(
        "face-interaction/{}/turn",
        action.identity.as_str()
    ))
}
