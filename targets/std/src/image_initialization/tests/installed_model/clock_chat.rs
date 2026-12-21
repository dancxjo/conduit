//! Exercise the installed owner's combined IMAGE entrance with a real local model.
use super::*;
use conduit_std_offers::{
    AmbientFaceProjection, AMBIENT_CLOCK_SOURCE_IMPLEMENTATION, AMBIENT_CLOCK_SOURCE_RESOURCE,
    AMBIENT_HOME_SOURCE_BASE, RESIDENT_CHAT_WORKSPACE_BYTES, TIME_EVERY_IMPLEMENTATION,
};

#[test]
#[ignore = "requires the selected local Ollama model"]
fn clock_and_chat_share_the_selected_face_base() {
    run_joint_reading(interactions::controlled::controlled_turn(
        "Pete, what time is it?",
        1,
    ));
}

#[test]
#[ignore = "requires local Ollama, Whisper equipment and an addressed 16 kHz mono S16LE time question"]
fn whisper_clock_question_reaches_the_acknowledged_joint_face() {
    run_joint_reading(whisper_turn("CONDUIT_PROOF_CLOCK_PCM"));
}

fn run_joint_reading(question: interactions::controlled::PreparedTurn) {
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
    let mut observer = JointFace {
        body: &body,
        plan: &plan,
        wake: &started,
        control: &ingress_control,
        clock: None,
        chat: None,
        terminal: AttachedReader::prepare(),
        question,
        reader: None,
        read: false,
    };
    let (done, end) = std::sync::mpsc::channel();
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
            &mut observer,
            |_, active| {
                started.set(active.clone()).unwrap();
                start.send(()).unwrap();
                Ok(crate::body_execution::BodyStartedAcknowledgment::LifecycleOnly)
            },
        );
        done.send(()).unwrap();
        outcome
    })
    .unwrap();
    assert!(
        outcome.report().failure.is_none(),
        "{:?}",
        outcome.report().failure
    );
    assert!(observer.read, "{:?}", outcome.report().terminal);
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
    terminal: AttachedReader,
    question: interactions::controlled::PreparedTurn,
    reader: Option<crate::spoken_face_mask::SpokenFaceSession>,
    read: bool,
}
impl crate::body_execution::BodyFaceContributionObserver for JointFace<'_> {
    fn contribute(
        &mut self,
        frame: CommittedFaceContribution,
    ) -> Result<(), crate::body_execution::ReturnedFaceContribution> {
        use crate::spoken_face_mask::{ReaderCommand, SpokenFaceSession};
        use conduit_face::{
            BodyFace, FaceContext, FaceContribution, FaceContributionRole, FaceFocus, FaceNames,
            FaceUtteranceProvenance,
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
            return Ok(());
        };
        assert!(!clock.scope().is_retired() && !chat.scope().is_retired());
        assert_eq!(clock.scope().body_play(), chat.scope().body_play());
        let clock = clock.fragment();
        let chat = chat.fragment();
        assert_ne!(clock.basis.checked_plot_id, chat.basis.checked_plot_id);
        let face = BodyFace::project_with_inspection_routes(
            self.body,
            self.wake.get().unwrap(),
            self.plan,
            if self.reader.is_some() { 2 } else { 1 },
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
        if self.reader.is_some() && (!is_clock || self.read) {
            return Ok(());
        }
        let show = self.terminal.present(&face);
        let Some(reader) = self.reader.as_mut() else {
            let mut reader = SpokenFaceSession::new(face, show).unwrap();
            assert!(reader.next_segment().unwrap().is_none());
            self.reader = Some(reader);
            return Ok(());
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
        let names = conduit_text::AddressSet::new(&["Pete Oakesworth", "Pete"]).unwrap();
        let turn = self.question.qualified_turn();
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
        self.terminal.retire();
        self.read = true;
        self.control
            .request_stop(crate::RunControlRequestId::new("joint-read").unwrap())
            .unwrap();
        Ok(())
    }
}

// The observer owns a local terminal provider. Only the attached Mask's
// acknowledged Show can be used to read this revision of the Body Face.
struct AttachedReader {
    host: StdHost,
    foreground: std::os::unix::net::UnixStream,
    execution: crate::terminal_mask_execution::HostedTerminalMaskExecution,
}

impl AttachedReader {
    fn prepare() -> Self {
        let mut host = StdHost::new();
        let (provider, foreground) = std::os::unix::net::UnixStream::pair().unwrap();
        host.attach_terminal_mask(provider).unwrap();
        let execution = host.prepare_terminal_mask_execution().unwrap();
        Self {
            host,
            foreground,
            execution,
        }
    }

    fn retire(&mut self) {
        use crate::terminal_face_mask::TerminalMaskExecution;
        assert!(self.execution.has_pending_play());
        self.execution.close_without_input().unwrap();
        assert!(!self.execution.has_pending_play());
    }

    fn present(&mut self, face: &conduit_face::Face) -> conduit_face::MaskShow {
        use crate::hosted_terminal_mask_host::receive_terminal_frame_and_ack;
        use sha2::{Digest, Sha256};
        if self.execution.has_pending_play() {
            self.retire();
        }
        std::thread::scope(|scope| {
            let foreground = &mut self.foreground;
            let client = scope.spawn(move || {
                let mut output = Vec::new();
                let receipt = receive_terminal_frame_and_ack(foreground, &mut output).unwrap();
                assert_eq!(receipt.bytes_written as usize, output.len());
                let frame = std::str::from_utf8(&output).unwrap();
                let clock = face
                    .properties
                    .iter()
                    .find(|p| p.name == "local-time")
                    .unwrap();
                let conduit_face::FacePropertyValue::Text(time) = &clock.value else {
                    panic!("expected the current civil clock");
                };
                assert!(frame.contains("Body Chat"));
                assert!(frame.contains(time.as_str()));
                receipt
            });
            let show = self
                .host
                .represent_attached_terminal_face_with_execution(face, &mut self.execution)
                .unwrap();
            let receipt = client.join().unwrap();
            assert_eq!(
                receipt.show_sha256,
                <[u8; 32]>::from(Sha256::digest(show.show_id.as_str().as_bytes()))
            );
            show.validate(face).unwrap();
            show
        })
    }
}
