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
            _ => "Could you tell me the time?",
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
        ] {
            let other = conduit_tongues::encode_committed_user_message(&recognize(text)).unwrap();
            assert!(reader
                .command_committed_reading(face, show, &other, Some(&addresses), sequence + 1)
                .unwrap()
                .is_none());
        }
        let statement = conduit_tongues::encode_committed_user_message(&recognize(
            "My name is Pete Oakesworth.",
        ))
        .unwrap();
        assert_eq!(
            reader.route_committed_turn(face, show, &statement, Some(&addresses), sequence + 1),
            Ok(crate::spoken_face_mask::CommittedSpokenTurn::ChatUnavailable)
        );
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
        assert!(matches!(
            reader.route_committed_turn(face, show, &encoded, Some(&addresses), sequence + 1),
            Ok(crate::spoken_face_mask::CommittedSpokenTurn::Reading(reading)) if reading.reading
        ));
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
        let direct = crate::spoken_face_mask::direct_property_wording(
            face,
            &crate::spoken_face_mask::ReaderCommand::ReadCurrentTime,
        )
        .unwrap();
        assert_eq!(direct.as_deref(), Some(packet.segment.text.as_str()));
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
