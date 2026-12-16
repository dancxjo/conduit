use super::*;
use conduit_face::{BodyFace, FaceContext, FaceFocus};

#[path = "../../../../../../semantics/face/tests/common/mod.rs"]
mod common;

#[test]
fn delayed_spoken_reading_refuses_a_changed_play_face_or_show_before_output() {
    let body = conduit_body::Body::born(
        "source/pete".into(),
        "checked/conversation".into(),
        1,
        "sign/born".into(),
    )
    .unwrap();
    let (body, wake) = body.wake(2, "sign/woke".into()).unwrap();
    let project = |revision| {
        BodyFace::project(
            &body,
            Some(&wake),
            revision,
            FaceContext::Overview,
            FaceFocus::Body,
            vec![],
        )
        .unwrap()
        .face
    };
    let face = project(1);
    let show = common::available_mask_show(&face);
    let changed = project(2);
    let changed_show = common::available_mask_show(&changed);
    let play = tests::fixture_play("source/pete", 2);
    let mut successor = play.clone();
    successor.play_sequence += 1;
    let mut host = StdHost::new_with_config(conduit_std_host::StdHostConfig {
        host_id: "host/pete-playback-test".into(),
        boot_id: "boot/pete-playback-test".into(),
        offer_generation: conduit_core::OfferGeneration(1),
    });
    let control = RunControl::default();

    for (current_play, current_face, current_show) in [
        (&successor, &face, &show),
        (&play, &changed, &show),
        (&play, &face, &changed_show),
    ] {
        let mut reader = selected_reader(&face, &show)
            .map_err(SpeechFailure::detail)
            .unwrap();
        reader
            .command(&face, &show, ReaderCommand::Summary, 1)
            .unwrap();
        let prepared = PreparedSpokenReading {
            play: play.clone(),
            reader,
        };
        assert!(matches!(
            prepared.play(&mut host, None, &control, current_play, current_face, current_show),
            Err(SpeechFailure::Refused(detail)) if detail.contains("current Body encounter")
        ));
    }
}

#[test]
fn selected_speech_fore_reads_the_name_and_latest_clock_without_readdress() {
    use conduit_body::{Body, BodyPlan, BodyPlotPlan, ResidentPlot};
    use conduit_core::{port_id, BaseImplementationId};
    use conduit_planner::{ConnectionQueueLimits, ForeBoundaryKey, PlanningOptions};
    use conduit_tongues::{RecognitionEvent, SegmentId, TextRole};

    let source = crate::plot_source::parse(
        r#"plot committed-input (
            >> events: speech/recognition-event@1...|
            turn: ChatMessage...| >>
        ) {
            commit: speech/commit-recognized-turn
            events >> commit.events
            commit.message >> turn
        }"#,
    )
    .unwrap();
    let checked = source.expand_entry_for_authoring().unwrap();
    let host = StdHost::new_with_config(conduit_std_host::StdHostConfig {
        host_id: "host/spoken-input-proof".into(),
        boot_id: "boot/spoken-input-proof".into(),
        offer_generation: conduit_core::OfferGeneration(1),
    });
    let mut offer = host.advertisement().clone();
    offer.capabilities = vec![conduit_std_offers::recognized_turn_commit_offer()];
    let hosts = [offer];
    let placements =
        conduit_planner::default_expanded_placements(&checked.expanded, &hosts).unwrap();
    let boundaries = [
        (
            PortDirection::Input,
            "events",
            conduit_tongues::MAXIMUM_RECOGNITION_EVENT_BYTES,
        ),
        (
            PortDirection::Output,
            "turn",
            conduit_tongues::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES,
        ),
    ]
    .into_iter()
    .map(|(direction, name, bytes)| {
        (
            ForeBoundaryKey {
                direction,
                front_port_id: port_id(name),
                track: ConnectionTrack::Payload,
            },
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: bytes as u32,
            },
        )
    })
    .collect();
    let plan = conduit_planner::plan_expanded_authoring_with_options(
        &checked,
        &hosts,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        PlanningOptions {
            connection_bases: &Default::default(),
            line_candidates: &Default::default(),
            connection_item_capacity: 1,
            connection_byte_capacity: conduit_tongues::MAXIMUM_RECOGNITION_EVENT_BYTES as u32,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundaries,
    )
    .unwrap();
    let resident = ResidentPlot::new(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
    );
    let body = Body::born(
        resident.source_document_id.clone(),
        resident.checked_plot_id.clone(),
        1,
        "sign/born".into(),
    )
    .unwrap();
    let (body, wake) = body.wake(2, "sign/woke".into()).unwrap();
    let plan = BodyPlan::seal(
        &wake,
        vec![BodyPlotPlan {
            plot: resident,
            plan,
        }],
    )
    .unwrap();
    let play = BodyPlayIdentity::bind(&plan, 1);
    let fragment = &plan.plots[0].plan.fragments[0];
    let mut wrong_revision = fragment.clone();
    wrong_revision.placements[0].kind_contract_revision = "speech/commit-other@1".into();
    assert!(selected_commit_fore(&wrong_revision).is_err());
    let origin = PreparedBodyFragment::prepare(&wake, &plan, &play, fragment).unwrap();
    let face = BodyFace::project_with_names(
        &body,
        Some(&wake),
        1,
        FaceContext::Overview,
        FaceFocus::Body,
        vec![],
        conduit_face::FaceNames {
            body_name: Some("Pete Oakesworth"),
            resident_plots: &[],
        },
    )
    .unwrap()
    .face;
    let mut attention = SpokenAttention::new(
        play.clone(),
        conduit_text::AddressSet::new(&["Pete"]).unwrap(),
        std::time::Duration::from_secs(60),
    );

    for (sequence, (text, time, expected, source)) in [
        (
            "Pete, what is your full name?",
            "08:23:00",
            "My name is Pete Oakesworth.",
            "canonical-name",
        ),
        (
            "What time is it?",
            "08:24:00",
            "It is 8:24 AM.",
            "local-time",
        ),
        (
            "What time is it now?",
            "08:25:00",
            "It is 8:25 AM.",
            "local-time",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let sequence = sequence as u64;
        let face = with_clock(&face, sequence + 1, time);
        let show = common::available_mask_show(&face);
        let message =
            conduit_tongues::committed_user_message(&RecognitionEvent::CommittedSegment {
                role: TextRole::Recognition,
                segment_id: SegmentId(format!("name-{sequence}")),
                text: text.into(),
                words: vec![],
                language: None,
                speaker_id: None,
                confidence: None,
            })
            .unwrap()
            .unwrap();
        let delivery = ExternalForeDelivery::new(
            port_id("turn"),
            ConnectionTrack::Payload,
            conduit_core::kind_id(conduit_tongues::CHAT_MESSAGE_VALUE_KIND),
            sequence,
            conduit_tongues::encode_committed_user_message(&message).unwrap(),
        );
        let prepared = prepare_committed_turn(
            &face,
            &show,
            &play,
            origin,
            &delivery,
            &mut attention,
            sequence + 1,
        )
        .map_err(SpeechFailure::detail)
        .unwrap();
        let PreparedSpokenTurn::Reading(mut reading) = prepared else {
            panic!("expected a Body Face reading")
        };
        let mut stale_play = play.clone();
        stale_play.play_sequence += 1;
        assert!(reading.offer_batch(&stale_play, &face, &show).is_err());
        let batch = reading
            .offer_batch(&play, &face, &show)
            .map_err(SpeechFailure::detail)
            .unwrap()
            .unwrap();
        assert!(reading.offer_batch(&play, &face, &show).is_err());
        let [packet] = batch.segments.as_slice() else {
            panic!("expected one name or clock segment")
        };
        assert_eq!(packet.segment.text, expected);
        let Some(conduit_face::FaceUtteranceProvenance::Property(property)) =
            &packet.clause_provenance
        else {
            panic!("reading must retain the source property");
        };
        assert_eq!(face.properties[*property.index() as usize].name, source);
        let cancelled = reading
            .acknowledge_batch(SpokenBatchDelivery::Cancelled)
            .map_err(SpeechFailure::detail)
            .unwrap()
            .unwrap();
        assert_eq!(
            cancelled.outcome,
            conduit_std_host::spoken_face_mask::SpokenTurnOutcome::Cancelled
        );
    }
}

fn with_clock(base: &Face, revision: u64, time: &str) -> Face {
    use conduit_face::{
        FaceDisclosure, FaceDisclosureLevel, FaceProperty, FacePropertyValue, FaceRole, FaceSubject,
    };

    let clock = "clock/fixture";
    let mut subjects = base.subjects.clone();
    subjects.push(FaceSubject {
        identity: clock.into(),
        role: FaceRole::Semantic(conduit_core::kind_id("time/civil-observation")),
        name: "Clock".into(),
    });
    let mut properties = base.properties.clone();
    properties.push(FaceProperty {
        subject: clock.into(),
        name: "local-time".into(),
        value: FacePropertyValue::Text(time.into()),
    });
    let mut disclosures = base.disclosures.clone();
    disclosures.push(FaceDisclosure {
        subject: clock.into(),
        level: FaceDisclosureLevel::Primary,
    });
    Face::new_with_semantics(
        revision,
        base.basis.clone(),
        subjects,
        base.relationships.clone(),
        properties,
        base.text.clone(),
        base.actions.clone(),
        disclosures,
    )
    .unwrap()
}
