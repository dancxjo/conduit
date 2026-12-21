use super::*;
use crate::spoken_face_mask::{available_mask_show, ReaderCommand, SpokenFaceSession};
use conduit_face::{
    Face, FaceBasis, FaceContributionBasis, FacePropertyValue, FaceUtteranceProvenance,
};
use sha2::Digest;

#[test]
fn ambient_clock_and_wallpaper_refresh_silently() {
    let zone = "America/Los_Angeles";
    let mut home = PreparedAmbientHomeObservation::prepare(
        zone,
        "127.0.0.1:80".parse().unwrap(),
        fixture_deck(),
    )
    .unwrap();
    let mut clock = PreparedAmbientClockWire::prepare(zone, "Weather unavailable").unwrap();
    let faces = conduit_semantic_catalog::PreparedAmbientFaces::prepare().unwrap();
    let basis = FaceContributionBasis {
        checked_plot_id: "checked/test-ambient".into(),
        plan_id: "plan/test-ambient".into(),
        active_play_id: "play/test-ambient".into(),
        required_interaction_context: None,
    };
    let mut observe = |revision, now| {
        let sample = clock.encode(now).unwrap();
        home.clock_bytes[..sample.len()].copy_from_slice(sample);
        let bytes = home.compose(sample.len()).unwrap();
        let fragment = faces
            .home_canonical_observation(basis.clone(), bytes)
            .unwrap();
        Face::new_with_semantics(
            revision,
            FaceBasis {
                body_id: None,
                wake_id: None,
                source_document_id: Some("source/test-ambient".into()),
                checked_plot_id: Some(basis.checked_plot_id.clone()),
                expanded_plot_id: Some("expanded/test-ambient".into()),
                plan_id: Some(basis.plan_id.clone()),
                active_play_id: Some(basis.active_play_id.clone()),
                sign_ids: Vec::new(),
            },
            fragment.subjects,
            fragment.relationships,
            fragment.properties,
            fragment.text,
            fragment.actions,
            fragment.disclosures,
        )
        .and_then(|face| face.with_composition(fragment.composition))
        .unwrap()
    };
    let initial = observe(1, 100_000);
    let show = available_mask_show(&initial);
    let mut reader = SpokenFaceSession::new(initial.clone(), show.clone()).unwrap();
    reader
        .command(&initial, &show, ReaderCommand::ReadAll, 1)
        .unwrap();
    let original = reader.take_text_readout().unwrap().unwrap().clauses;
    let wallpaper = |face: &Face| {
        face.properties
            .iter()
            .find_map(|property| match &property.value {
                FacePropertyValue::Content(bytes) => Some(bytes.clone()),
                _ => None,
            })
            .expect("Ambient Face must retain its wallpaper resource")
    };
    let original_wallpaper = wallpaper(&initial);
    let wallpaper_subject = initial
        .properties
        .iter()
        .find(|property| matches!(property.value, FacePropertyValue::Content(_)))
        .expect("Ambient wallpaper has a discoverable Subject")
        .subject
        .clone();
    let mut focused_face = initial.clone();
    let mut focused_show = show;

    let ask_clock = |reader: &mut SpokenFaceSession,
                     face: &Face,
                     show: &conduit_face::MaskShow,
                     sequence| {
        let command = ReaderCommand::requested_reading("read the clock").unwrap();
        reader.command(face, show, command, sequence).unwrap();
        let readout = reader.take_text_readout().unwrap().unwrap();
        let clock = face
            .subjects
            .iter()
            .find(|subject| {
                subject.role
                    == conduit_face::FaceRole::Semantic(conduit_core::kind_id(
                        "time/civil-observation",
                    ))
            })
            .unwrap();
        let wording = face
            .text
            .iter()
            .find(|item| item.subject == clock.identity)
            .unwrap();
        assert_eq!(readout.face_id, face.identity.as_str());
        assert_eq!(readout.show_id, show.show_id.as_str());
        assert_eq!(
            readout.clauses.as_slice(),
            std::slice::from_ref(&wording.text)
        );
        let recognize = |text: &str| {
            conduit_tongues::committed_user_message(
                &conduit_tongues::RecognitionEvent::CommittedSegment {
                    role: conduit_tongues::TextRole::Recognition,
                    segment_id: conduit_tongues::SegmentId(format!("clock-{sequence}")),
                    text: text.into(),
                    words: Vec::new(),
                    language: None,
                    speaker_id: None,
                    confidence: None,
                },
            )
            .unwrap()
            .unwrap()
        };
        let addresses = conduit_text::AddressSet::new(&["Pete Oakesworth", "Pete"]).unwrap();
        let question = recognize(match sequence {
            2 => "Pete, what time is it?",
            8 => "Pete Oakesworth, what’s the current time?",
            _ => "Could you tell me what time it is?",
        });
        let encoded = conduit_tongues::encode_committed_user_message(&question).unwrap();
        let mut invalid = recognize("What time is it?");
        invalid.source = "partial-recognition".into();
        let invalid = serde_json::to_vec(&invalid).unwrap();
        assert!(matches!(
            reader.command_committed_reading(face, show, &invalid, Some(&addresses), sequence + 1),
            Err(crate::spoken_face_mask::SpokenFaceRefusal::InvalidValue)
        ));
        for text in [
            "What are you doing?",
            "Another name, what time is it?",
            "What time did you say it was?",
            "Could you tell me what time it was?",
        ] {
            let other = conduit_tongues::encode_committed_user_message(&recognize(text)).unwrap();
            assert!(reader
                .command_committed_reading(face, show, &other, Some(&addresses), sequence + 1)
                .unwrap()
                .is_none());
        }
        let mut stale = face.clone();
        stale.revision += 1;
        assert!(matches!(
            reader.command_committed_reading(
                &stale,
                show,
                &encoded,
                Some(&addresses),
                sequence + 1
            ),
            Err(crate::spoken_face_mask::SpokenFaceRefusal::StaleFace)
        ));
        assert!(
            reader
                .command_committed_reading(face, show, &encoded, Some(&addresses), sequence + 1)
                .unwrap()
                .unwrap()
                .reading
        );
        let packet = reader.next_segment().unwrap().unwrap();
        let Some(FaceUtteranceProvenance::Property(source)) = &packet.clause_provenance else {
            panic!("time must retain its exact property provenance");
        };
        let property = &face.properties[*source.index() as usize];
        assert_eq!(property.subject, clock.identity);
        assert_eq!(property.name, "local-time");
        let FacePropertyValue::Text(time) = &property.value else {
            panic!("civil time must be text")
        };
        let time = chrono::NaiveTime::parse_from_str(time, "%H:%M:%S").unwrap();
        assert_eq!(
            packet.segment.text,
            format!(
                "It is {}:{:02} {}.",
                chrono::Timelike::hour12(&time).1,
                chrono::Timelike::minute(&time),
                if chrono::Timelike::hour(&time) >= 12 {
                    "PM"
                } else {
                    "AM"
                }
            )
        );
        let terminal = reader
            .acknowledge(crate::spoken_face_mask::SpokenDelivery::Cancelled)
            .unwrap()
            .unwrap();
        assert_eq!(
            terminal.outcome,
            crate::spoken_face_mask::SpokenTurnOutcome::Cancelled
        );
        let mut correlation = sha2::Sha256::new();
        correlation.update(b"committed-recognition-message\0");
        correlation.update((encoded.len() as u64).to_le_bytes());
        correlation.update(&encoded);
        assert_eq!(
            terminal.correlation_sha256,
            format!("{:x}", correlation.finalize())
        );
        wording.text.clone()
    };
    let mut previous_clock = ask_clock(&mut reader, &focused_face, &focused_show, 2);
    for (revision, time) in [(2, 160_000), (3, 400_000)] {
        reader
            .command(
                &focused_face,
                &focused_show,
                ReaderCommand::FocusSubject(wallpaper_subject.clone()),
                revision * 3,
            )
            .unwrap();
        assert!(reader.take_text_readout().unwrap().is_some());
        let updated = observe(revision, time);
        assert_eq!(initial.subjects, updated.subjects);
        assert_eq!(wallpaper(&updated) == original_wallpaper, revision == 2);
        let show = available_mask_show(&updated);
        reader
            .refresh_silently(updated.clone(), show.clone())
            .unwrap();
        assert!(reader.next_segment().unwrap().is_none());
        assert!(reader.take_text_readout().unwrap().is_none());
        assert!(matches!(
            &reader.focused_clause().provenance,
            FaceUtteranceProvenance::Subject(subject) if subject.identity() == &wallpaper_subject
        ));
        reader
            .command(&updated, &show, ReaderCommand::ReadAll, revision * 3 + 1)
            .unwrap();
        let readout = reader.take_text_readout().unwrap().unwrap().clauses;
        assert_ne!(readout, original);
        let readout = readout.join(" ");
        assert!(readout.contains(zone));
        let time = updated
            .properties
            .iter()
            .find_map(|property| match &property.value {
                FacePropertyValue::Text(time) if property.name == "local-time" => Some(time),
                _ => None,
            })
            .expect("Ambient Face must retain its local time");
        assert!(readout.contains(time));
        let current_clock = ask_clock(&mut reader, &updated, &show, revision * 3 + 2);
        assert_ne!(current_clock, previous_clock);
        previous_clock = current_clock;
        focused_face = updated;
        focused_show = show;
    }
}

#[test]
fn current_civil_clock_reading_preserves_the_resident_chat_action() {
    use conduit_body::{
        Body, BodyConversationContext, BodyPlan, BodyPlayIdentity, BodyPlotPlan, HostPresenceClock,
        HostPresenceClockScale, HostPresenceTable, ResidentPlot,
    };
    use conduit_chat::{
        decode_resident_chat_fragment, ChatConnectionState, ChatFaceConfiguration, ChatFaceState,
        CHAT_SEND_ACTION,
    };
    use conduit_face::{
        BodyFace, FaceContext, FaceContribution, FaceContributionRole, FaceFocus, FaceNames,
    };

    let chat = ResidentPlot::new("source/chat".into(), "checked/chat".into());
    let clock = ResidentPlot::new("source/clock".into(), "checked/clock".into());
    let body = Body::born(
        chat.source_document_id.clone(),
        chat.checked_plot_id.clone(),
        1,
        "sign/born".into(),
    )
    .unwrap()
    .admit_plot(clock.clone(), "sign/clock".into())
    .unwrap();
    let (_, foreign_wake) = body.wake(3, "sign/other-wake".into()).unwrap();
    let (body, wake) = body.wake(2, "sign/wake".into()).unwrap();
    let presence = HostPresenceTable::new(
        body.body_id.clone(),
        HostPresenceClock::new(
            "clock/chat-fixture".into(),
            HostPresenceClockScale::Milliseconds,
            1,
            0,
        )
        .unwrap(),
        30_000,
    )
    .unwrap();
    let context = BodyConversationContext::from_current_truth(
        "Pete Oakesworth",
        &body,
        &wake,
        &presence,
        None,
        &[],
    )
    .unwrap();
    let plans = [&chat, &clock]
        .into_iter()
        .map(|plot| BodyPlotPlan {
            plot: plot.clone(),
            plan: conduit_core::seal_plan(
                conduit_core::PlotIdentity {
                    source_document_id: plot.source_document_id.clone(),
                    checked_plot_id: plot.checked_plot_id.clone(),
                    expanded_plot_id: format!("expanded/{}", plot.checked_plot_id.as_str()).into(),
                },
                vec![],
            ),
        })
        .collect();
    let plan = BodyPlan::seal(&wake, plans).unwrap();
    let play = BodyPlayIdentity::bind(&plan, 3);
    let wake = wake
        .body_plan_ready(&plan, "sign/plan".into())
        .unwrap()
        .body_play_started(&plan, &play, "sign/play".into())
        .unwrap();
    let basis = |plot: &ResidentPlot| FaceContributionBasis {
        checked_plot_id: plot.checked_plot_id.clone(),
        plan_id: plan.plan_id.clone(),
        active_play_id: play.active_play_id.clone(),
        required_interaction_context: None,
    };
    let mut state = ChatFaceState::new(ChatFaceConfiguration {
        title: "Chat".into(),
        history_label: "Conversation".into(),
        input_label: "Message".into(),
        submit_label: "Send".into(),
        status_label: "Body".into(),
        maximum_history_items: 16,
        maximum_message_bytes: 256,
    })
    .unwrap();
    state
        .set_connection(ChatConnectionState::Connected)
        .unwrap();
    state
        .receive_committed_human("speech/ask/turn", b"Hello?")
        .unwrap();
    state
        .receive_reply_for_current_turn(
            conduit_chat::BodyChatReplySegment::new(0, "I am listening.".into(), 1).unwrap(),
        )
        .unwrap();
    state.finish_body_reply_stream().unwrap();
    let chat_face = state.face_for_body(&context).unwrap();
    let standalone_basis = chat_face.basis.clone();
    let chat_face = chat_face
        .with_basis(FaceBasis {
            body_id: Some(context.body_id.clone()),
            wake_id: Some(context.wake_id.clone()),
            ..standalone_basis
        })
        .unwrap();
    let chat_bytes = serde_json::to_vec(&chat_face).unwrap();
    const WORKSPACE: usize = 512 * 1024;
    let mut foreign_play = play.clone();
    foreign_play.wake_id = foreign_wake.wake_id;
    assert!(decode_resident_chat_fragment(
        &chat_bytes,
        &foreign_play,
        chat.checked_plot_id.clone(),
        WORKSPACE
    )
    .is_err());
    assert!(
        decode_resident_chat_fragment(&chat_bytes, &play, chat.checked_plot_id.clone(), 1).is_err()
    );
    let chat_fragment =
        decode_resident_chat_fragment(&chat_bytes, &play, chat.checked_plot_id.clone(), WORKSPACE)
            .unwrap();
    let projector = conduit_semantic_catalog::PreparedAmbientFaces::prepare().unwrap();
    let mut clock_wire =
        PreparedAmbientClockWire::prepare("America/Los_Angeles", "Weather unavailable").unwrap();
    let mut project = |revision, now| {
        let clock_fragment = projector
            .clock_canonical_observation(basis(&clock), clock_wire.encode(now).unwrap())
            .unwrap();
        BodyFace::project_with_inspection_routes(
            &body,
            &wake,
            &plan,
            revision,
            FaceContext::Overview,
            FaceFocus::Body,
            vec![
                FaceContribution::from_face(
                    FaceContributionRole::Foreground,
                    chat_fragment.clone(),
                ),
                FaceContribution::from_face(
                    FaceContributionRole::Inspection,
                    clock_fragment.clone(),
                ),
            ],
            FaceNames {
                body_name: Some("Pete Oakesworth"),
                resident_plots: &[],
            },
            &[&chat_fragment.basis, &clock_fragment.basis],
        )
        .unwrap()
        .face
    };

    let first = project(4, 100_000);
    let first_show = available_mask_show(&first);
    let mut reader = SpokenFaceSession::new(first.clone(), first_show.clone()).unwrap();
    let current = project(5, 160_000);
    let current_show = available_mask_show(&current);
    reader
        .refresh_silently(current.clone(), current_show.clone())
        .unwrap();
    assert!(reader.take_text_readout().unwrap().is_none());
    assert!(reader
        .command(&current, &first_show, ReaderCommand::ReadCurrentTime, 1)
        .is_err());
    assert!(current
        .actions
        .iter()
        .any(|action| action.identity == CHAT_SEND_ACTION && action.availability.is_available()));
    reader
        .command(&current, &current_show, ReaderCommand::ReadCurrentTime, 2)
        .unwrap();
    let packet = reader.next_segment().unwrap().unwrap();
    assert_eq!(packet.segment.text, "It is 4:02 PM.");
    let Some(FaceUtteranceProvenance::Property(source)) = packet.clause_provenance else {
        panic!("spoken time must cite the observation property");
    };
    let property = &current.properties[*source.index() as usize];
    assert_eq!(property.name, "local-time");
    assert_eq!(property.value, FacePropertyValue::Text("16:02:40".into()));
}
