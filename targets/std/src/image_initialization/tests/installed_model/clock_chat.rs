//! Exercise the installed owner's combined IMAGE entrance with a real local model.
mod events;
mod terminal;
use super::*;
use conduit_std_offers::{
    AmbientFaceProjection, AMBIENT_CLOCK_SOURCE_IMPLEMENTATION, AMBIENT_CLOCK_SOURCE_RESOURCE,
    AMBIENT_HOME_SOURCE_BASE, RESIDENT_CHAT_WORKSPACE_BYTES, TIME_EVERY_IMPLEMENTATION,
};
use events::Event;
use terminal::AttachedReader;

#[test]
#[ignore = "requires the selected local Ollama model"]
fn clock_and_chat_share_the_selected_face_base() {
    let (frames, events) = events::channel();
    run_joint_reading(None, frames, events);
}

#[test]
#[ignore = "requires local Ollama, Whisper equipment and 16 kHz mono S16LE clock and activity questions"]
fn whisper_clock_question_reaches_the_acknowledged_joint_face() {
    let mut adapter = whisper_adapter();
    let clips = [
        recorded_samples("CONDUIT_PROOF_CLOCK_PCM"),
        recorded_samples("CONDUIT_PROOF_ACTIVITY_PCM"),
    ];
    let (request, start) = std::sync::mpsc::sync_channel(1);
    let (frames, events) = events::channel();
    let ready = frames.0.clone();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            for (index, samples) in clips.iter().enumerate() {
                let Ok(sequence) = start.recv() else { return };
                assert_eq!(sequence, index as u64 + 1);
                let turn = whisper_turn(&mut adapter, samples, sequence);
                if ready
                    .send(Event::Recognized(turn, std::time::Instant::now()))
                    .is_err()
                {
                    return;
                }
            }
        });
        run_joint_reading(Some(request), frames, events);
    });
}

use interactions::controlled::PreparedTurn;
fn run_joint_reading(
    input: Option<std::sync::mpsc::SyncSender<u64>>,
    mut frames: events::Frames,
    events: std::sync::mpsc::Receiver<Event>,
) {
    let (endpoint, weather, start) =
        crate::ambient_home_observation::tests::weather_fixture_after_start();
    let adapter = discover();
    let projection = AmbientFaceProjection::Clock;
    let source_kind = conduit_semantic_catalog::AMBIENT_CLOCK_KIND;
    let face_kind = projection.kind();
    let face_implementation = projection.implementation();
    let workspace = conduit_semantic_catalog::ambient_home_workspace_bytes().unwrap();
    let mut equipment = chat_equipment(RESIDENT_CHAT_WORKSPACE_BYTES + workspace as usize, 2);
    equipment.push_str(&format!(
        r#"  base = {{kind: "{AMBIENT_HOME_SOURCE_BASE}", implementation: "{AMBIENT_CLOCK_SOURCE_IMPLEMENTATION}", initialization: {{timezone: "America/Los_Angeles", weather_endpoint: "{endpoint}", source_pool: "ambient/source", memory_pool: "ambient/worker-memory", provider_access: "operator-admitted", photo_source: "disabled"}}}}
  capability = {{kind: "time/every", pinned_implementation: "{TIME_EVERY_IMPLEMENTATION}"}}
  capability = {{kind: "{source_kind}", pinned_implementation: "{AMBIENT_CLOCK_SOURCE_IMPLEMENTATION}"}}
  capability = {{kind: "{face_kind}", pinned_implementation: "{face_implementation}"}}
  need = {{id: "ambient/source", class: "{AMBIENT_CLOCK_SOURCE_RESOURCE}", slots: 1, bytes: 8192}}
  need = {{id: "ambient/worker-memory", class: "conduit.resource/runtime-memory@1", slots: 67108864, bytes: 67108864}}
"#
    ));
    let source = model_source(adapter.offer(), &equipment)
        .replace("heap_arena_bytes: 67108864", "heap_arena_bytes: 134217728");
    let catalog = conduit_workspace_make::catalog();
    let checked = check_host_configuration(
        parse_host_configuration_conduit(&source).unwrap(),
        &catalog,
        &conduit_workspace_make::package_set(),
    )
    .unwrap();
    let image = image(&source);
    let config = StdHostConfig {
        host_id: "host/clock-chat".into(),
        boot_id: "boot/clock-chat".into(),
        offer_generation: OfferGeneration(1),
    };
    let offer = conduit_std_offers::ambient_clock_source_offer().unwrap();
    let requirement = &offer.authority_requirements[0];
    let grant = conduit_core::AuthorityGrant {
        grant_id: "grant/fixture-clock".into(),
        contract_id: requirement.contract_id.clone(),
        host_call_contract_id: requirement.host_call_contract_id.clone(),
        subject_kind: offer.kind_id,
        host_id: config.host_id.clone(),
        boot_id: config.boot_id.clone(),
        capability_id: offer.capability_id,
    };
    let chat = resident_chat();
    let body = conduit_body::Body::born(
        chat.expanded.source_document_id.clone(),
        chat.expanded.checked_plot_id.clone(),
        1,
        "sign/clock-chat-born".into(),
    )
    .unwrap();
    // SAFETY: this fixture owns the bound loopback endpoint and its exact grant.
    // No photo acquisition or physical playback is selected.
    let mut host = unsafe {
        StdHost::from_selected_ambient_owner_image_with_conversation(
            config,
            &image,
            &catalog,
            &checked,
            None,
            grant,
            || panic!("clock-only source requested photographs"),
            None,
            None,
            None,
            crate::ambient_home_observation::AmbientConversationEquipment {
                local_model: Some(Box::new(adapter)),
                body: Some(body.body_id.clone()),
            },
        )
    }
    .unwrap();
    for kind in [
        source_kind,
        face_kind,
        conduit_chat::COMMITTED_CHAT_TURNS_FACE_KIND,
    ] {
        assert!(
            host.advertisement()
                .capabilities
                .iter()
                .any(|offer| offer.kind_id.as_str() == kind),
            "missing {kind}"
        );
    }
    use conduit_body::{
        BodyConversationContext, BodyPlan, BodyPlotPlan, HostPresenceClock, HostPresenceClockScale,
        HostPresenceTable, ResidentPlot,
    };
    let clock = crate::ambient_home_observation::tests::funded_image::selected_ambient_plot(
        &host, projection,
    );
    let body = body
        .admit_plot(clock.plot.clone(), "sign/admit-clock".into())
        .unwrap();
    let (body, wake) = body.wake(2, "sign/wake".into()).unwrap();
    let table = HostPresenceTable::new(
        body.body_id.clone(),
        HostPresenceClock::new(
            "proof/presence".into(),
            HostPresenceClockScale::Milliseconds,
            1,
            0,
        )
        .unwrap(),
        30000,
    )
    .unwrap();
    let context = BodyConversationContext::from_current_truth(
        "Pete Oakesworth",
        &body,
        &wake,
        &table,
        None,
        &[],
    )
    .unwrap();
    host.install_body_conversation_context(&context).unwrap();
    let plan = chat_plan(&host, &chat);
    let ingress_control = crate::RunControl::default();
    let ingress =
        crate::BodyLiveForeQueue::for_resident_chat_plan(&plan, ingress_control.clone()).unwrap();
    let chat_plot = ResidentPlot::new(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
    );
    let plan = BodyPlan::seal(
        &wake,
        vec![
            BodyPlotPlan {
                plot: chat_plot,
                plan,
            },
            clock,
        ],
    )
    .unwrap();
    let started = std::sync::OnceLock::new();
    let expect_reply = input.is_some();
    let mut observer = JointFace {
        body: &body,
        plan: &plan,
        wake: &started,
        control: &ingress_control,
        clock: None,
        chat: None,
        terminal: AttachedReader::prepare(),
        input,
        revision: 0,
        ingress: &ingress,
        awaiting: None,
        answered: false,
        reader: None,
        read: false,
    };
    let (done, end) = std::sync::mpsc::sync_channel(1);
    let outcome = std::thread::scope(|scope| {
        let stop = ingress_control.clone();
        scope.spawn(move || {
            if end
                .recv_timeout(std::time::Duration::from_secs(20))
                .is_err()
            {
                let _ =
                    stop.request_stop(crate::RunControlRequestId::new("joint-deadline").unwrap());
            }
        });
        let reader = &mut observer;
        scope.spawn(move || {
            // Bound shutdown even if the kernel panics before sending Stop.
            while let Ok(event) = events.recv_timeout(std::time::Duration::from_secs(20)) {
                match event {
                    Event::Frame(frame) => reader.contribute(frame),
                    Event::Recognized(turn, ready) => {
                        eprintln!("Recognition dispatch delay {:?}", ready.elapsed());
                        reader.recognized(turn);
                    }
                    Event::Stop => break,
                }
            }
        });
        let outcome = host.run_selected_image_body_plan_with_resident_chat_to(
            crate::body_execution::BodyRunRequest {
                wake: &wake,
                plan: &plan,
                control: &ingress_control,
                keyboard: None,
            },
            &ingress,
            &mut Vec::new(),
            &mut crate::ThreadTimer,
            &mut frames,
            |_, active| {
                started.set(active.clone()).unwrap();
                start.send(()).unwrap();
                Ok(crate::body_execution::BodyStartedAcknowledgment::LifecycleOnly)
            },
        );
        let _ = frames.0.send(Event::Stop);
        let _ = done.send(());
        outcome
    })
    .unwrap();
    assert!(
        outcome.report().failure.is_none(),
        "{:?}",
        outcome.report().failure
    );
    assert!(observer.read, "{:?}", outcome.report().terminal);
    assert_eq!(observer.answered, expect_reply);
    weather.join().unwrap();
    for frame in [observer.clock.unwrap(), observer.chat.unwrap()] {
        assert!(frame.scope().is_retired());
        assert_eq!(frame.scope().body_play(), &outcome.report().play);
    }
}

use crate::body_execution::CommittedFaceContribution;
struct JointFace<'a> {
    body: &'a conduit_body::Body,
    plan: &'a conduit_body::BodyPlan,
    wake: &'a std::sync::OnceLock<conduit_body::Wake>,
    control: &'a crate::RunControl,
    clock: Option<CommittedFaceContribution>,
    chat: Option<CommittedFaceContribution>,
    ingress: &'a crate::BodyLiveForeQueue,
    input: Option<std::sync::mpsc::SyncSender<u64>>,
    revision: u64,
    awaiting: Option<String>,
    answered: bool,
    terminal: AttachedReader,
    reader: Option<crate::spoken_face_mask::SpokenFaceSession>,
    read: bool,
}
impl JointFace<'_> {
    fn contribute(&mut self, frame: CommittedFaceContribution) {
        use crate::spoken_face_mask::{ReaderCommand, SpokenFaceSession};
        use conduit_face::{
            BodyFace, FaceContext, FaceContribution, FaceContributionRole, FaceFocus, FaceNames,
        };
        let is_clock = frame
            .fragment()
            .properties
            .iter()
            .any(|p| p.name == "local-time");
        if is_clock {
            self.clock = Some(frame);
        } else {
            self.chat = Some(frame);
        }
        let (Some(clock), Some(chat)) = (&self.clock, &self.chat) else {
            return;
        };
        assert!(!clock.scope().is_retired() && !chat.scope().is_retired());
        assert_eq!(clock.scope().body_play(), chat.scope().body_play());
        if self.answered {
            return;
        }
        if let Some(turn) = self.awaiting.as_deref() {
            let reply = chat.fragment();
            let matches_turn = |p: &conduit_face::FaceProperty| matches!(&p.value, conduit_face::FacePropertyValue::Identity(id) if id == turn);
            if reply.properties.iter().any(|p| {
                p.name == conduit_chat::CHAT_CLOSED_BODY_REPLY_TURN_PROPERTY && matches_turn(p)
            }) {
                let response = reply
                    .text
                    .iter()
                    .filter(|text| {
                        reply.properties.iter().any(|p| {
                            p.name == "chat/reply-to-turn"
                                && p.subject == text.subject
                                && matches_turn(p)
                        })
                    })
                    .map(|t| t.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                assert_activity_reply(&response);
                eprintln!("Same-Wake activity reply: {response:?}");
                self.answered = true;
                self.awaiting = None;
                self.control
                    .request_stop(crate::RunControlRequestId::new("joint-reply").unwrap())
                    .unwrap();
            }
            return;
        }
        let clock = clock.fragment();
        let chat = chat.fragment();
        assert_ne!(clock.basis.checked_plot_id, chat.basis.checked_plot_id);
        self.revision += 1;
        let face = BodyFace::project_with_inspection_routes(
            self.body,
            self.wake.get().unwrap(),
            self.plan,
            self.revision,
            FaceContext::Overview,
            FaceFocus::Body,
            vec![
                FaceContribution::from_face(FaceContributionRole::Foreground, chat.clone()),
                FaceContribution::from_face(FaceContributionRole::Inspection, clock.clone()),
            ],
            FaceNames {
                body_name: Some("Pete Oakesworth"),
                resident_plots: &[],
            },
            &[&chat.basis, &clock.basis],
        )
        .unwrap()
        .face;
        assert!(
            face.actions
                .iter()
                .any(|a| a.identity == conduit_chat::CHAT_SEND_ACTION
                    && a.availability.is_available())
        );
        if self.reader.is_some() && !is_clock {
            return;
        }
        let show = self.terminal.present(&face);
        let Some(reader) = self.reader.as_mut() else {
            let mut reader = SpokenFaceSession::new(face, show).unwrap();
            assert!(reader.next_segment().unwrap().is_none());
            self.reader = Some(reader);
            if let Some(sender) = &self.input {
                sender.try_send(1).unwrap();
            }
            return;
        };
        let prior = reader.show().clone();
        assert_ne!(prior.show_id, show.show_id);
        assert_ne!(prior.show.active_play_id, show.show.active_play_id);
        assert_eq!(prior.planned_mask, show.planned_mask);
        reader.refresh_silently(face.clone(), show.clone()).unwrap();
        assert!(matches!(
            reader.command(&face, &prior, ReaderCommand::ReadCurrentTime, 1),
            Err(crate::spoken_face_mask::SpokenFaceRefusal::StaleShow)
        ));
        assert!(reader.next_segment().unwrap().is_none());
        if self.input.is_none() {
            self.recognized(interactions::controlled::controlled_turn(
                "Pete, what time is it?",
                1,
            ));
        }
    }

    fn recognized(&mut self, question: PreparedTurn) {
        use conduit_face::FaceUtteranceProvenance;
        let clock = self.clock.as_ref().unwrap();
        let chat = self.chat.as_ref().unwrap();
        assert!(!clock.scope().is_retired() && !chat.scope().is_retired());
        let clock = clock.fragment();
        let reader = self.reader.as_mut().unwrap();
        let face = reader.face().clone();
        assert_eq!(face.revision, self.revision);
        let show = reader.show().clone();
        let names = conduit_text::AddressSet::new(&["Pete Oakesworth", "Pete"]).unwrap();
        if self.read {
            let input = question.qualified_turn();
            let SpokenRecognitionInteraction::Chat(action) = reader
                .route_recognized_interaction(&face, &show, &input, Some(&names), 2)
                .unwrap()
            else {
                panic!("expected Chat")
            };
            assert_eq!(
                action.message().text.trim(),
                "What are you doing right now?"
            );
            assert_eq!(
                action
                    .submit_to_resident_chat(
                        self.chat.as_ref().unwrap(),
                        &face,
                        &show,
                        self.ingress
                    )
                    .unwrap(),
                crate::BodyLiveForeAdmission::Accepted { sequence: 0 }
            );
            self.awaiting = Some(action.message().turn_identity.clone());
            self.terminal.retire();
            return;
        }
        let turn = question.qualified_turn();
        let event = conduit_tongues::decode_recognition_event(turn.user_event().unwrap()).unwrap();
        let message = conduit_tongues::committed_user_message(&event)
            .unwrap()
            .unwrap();
        assert!(
            matches!(
                names.detect(&message.text).unwrap(),
                conduit_text::AddressDetection::Addressed(_)
            ),
            "the recorded question must address this Body"
        );
        let routed = reader
            .route_recognized_interaction(&face, &show, &turn, Some(&names), 1)
            .unwrap();
        assert!(matches!(
            routed,
            crate::spoken_face_mask::SpokenRecognitionInteraction::Reading(_)
        ));
        let packet = reader.next_segment().unwrap().unwrap();
        assert_eq!(packet.show_id, show.show_id.as_str());
        assert_eq!(packet.face_id, face.identity.as_str());
        assert_eq!(packet.face_revision, face.revision);
        let Some(FaceUtteranceProvenance::Property(source)) = packet.clause_provenance else {
            panic!("missing clock source")
        };
        let property = &face.properties[*source.index() as usize];
        assert_eq!(property.name, "local-time");
        assert!(clock.properties.contains(property));
        let conduit_face::FacePropertyValue::Text(value) = &property.value else {
            panic!("clock did not publish a civil time")
        };
        use chrono::Timelike;
        let minute = chrono::NaiveTime::parse_from_str(value, "%H:%M:%S").unwrap();
        assert_eq!(
            packet.segment.text,
            format!(
                "It is {}:{:02} {}.",
                (minute.hour() + 11) % 12 + 1,
                minute.minute(),
                if minute.hour() < 12 { "AM" } else { "PM" }
            )
        );
        // There is no audio sink in this proof. Interrupt the pending reading
        // before admitting another user turn, without claiming PCM completion.
        use crate::spoken_face_mask::{
            SpokenDelivery, SpokenRecognitionInteraction, SpokenTurnOutcome,
        };
        let receipt = reader
            .acknowledge(SpokenDelivery::Cancelled)
            .unwrap()
            .unwrap();
        assert_eq!(receipt.outcome, SpokenTurnOutcome::Cancelled);
        self.read = true;
        if let Some(sender) = &self.input {
            sender.try_send(2).unwrap();
            return;
        }
        self.terminal.retire();
        self.control
            .request_stop(crate::RunControlRequestId::new("joint-read").unwrap())
            .unwrap();
    }
}
