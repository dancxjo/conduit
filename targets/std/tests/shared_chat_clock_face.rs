use conduit_body::{Body, BodyPlan, BodyPlayIdentity, BodyPlotPlan, ResidentPlot};
use conduit_chat::{ChatConnectionState, ChatFaceConfiguration, ChatFaceState};
use conduit_core::{seal_plan, PlotIdentity};
use conduit_face::{
    BodyFace, Face, FaceContext, FaceContribution, FaceContributionBasis, FaceContributionRole,
    FaceDisclosure, FaceDisclosureLevel, FaceFocus, FaceFragment, FaceNames,
    FaceOperatorActionKind, FaceProperty, FacePropertyValue, FaceRole, FaceSubject,
};
#[path = "../../../semantics/face/tests/common/mod.rs"]
mod fixture;

fn fragment(face: Face, basis: FaceContributionBasis) -> FaceFragment {
    FaceFragment {
        basis,
        subjects: face.subjects,
        relationships: face.relationships,
        composition: face.composition,
        properties: face.properties,
        text: face.text,
        actions: face.actions,
        disclosures: face.disclosures,
        temporal_references: face.temporal_references,
        temporal_facts: face.temporal_facts,
    }
}

#[test]
fn selected_chat_and_clock_share_one_body_play() {
    let chat = ResidentPlot::new("source/chat".into(), "checked/chat".into());
    let clock = ResidentPlot::new("source/clock".into(), "checked/clock".into());
    let body = Body::born(
        chat.source_document_id.clone(),
        chat.checked_plot_id.clone(),
        1,
        "sign/born".into(),
    )
    .unwrap();
    let body = body.admit_plot(clock.clone(), "sign/clock".into()).unwrap();
    let (body, wake) = body.wake(2, "sign/wake".into()).unwrap();
    let plans = [chat.clone(), clock.clone()]
        .into_iter()
        .map(|plot| {
            let plan = seal_plan(
                PlotIdentity {
                    source_document_id: plot.source_document_id.clone(),
                    checked_plot_id: plot.checked_plot_id.clone(),
                    expanded_plot_id: format!("expanded/{}", plot.checked_plot_id.as_str()).into(),
                },
                vec![],
            );
            BodyPlotPlan { plot, plan }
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
        plan_id: play.plan_id.clone(),
        active_play_id: play.active_play_id.clone(),
        required_interaction_context: None,
    };
    let mut chat_state = ChatFaceState::new(ChatFaceConfiguration {
        title: "Chat".into(),
        history_label: "Conversation".into(),
        input_label: "Message".into(),
        submit_label: "Send".into(),
        status_label: "Body".into(),
        maximum_history_items: 16,
        maximum_message_bytes: 256,
    })
    .unwrap();
    chat_state
        .set_connection(ChatConnectionState::Connected)
        .unwrap();
    chat_state.receive(b"Remember the cabinet label.").unwrap();
    let chat_fragment = fragment(chat_state.face().unwrap(), basis(&chat));
    let subject = "fixture/ambient/clock";
    let clock_fragment = FaceFragment {
        basis: basis(&clock),
        subjects: vec![FaceSubject {
            identity: subject.into(),
            role: FaceRole::Semantic(conduit_core::kind_id("time/civil-observation")),
            name: "Local time".into(),
        }],
        relationships: vec![],
        composition: vec![],
        properties: vec![FaceProperty {
            subject: subject.into(),
            name: "local-time".into(),
            value: FacePropertyValue::Text("16:00:35".into()),
        }],
        text: vec![],
        actions: vec![],
        disclosures: vec![FaceDisclosure {
            subject: subject.into(),
            level: FaceDisclosureLevel::Primary,
        }],
        temporal_references: vec![],
        temporal_facts: vec![],
    };
    let routes = [&chat_fragment.basis, &clock_fragment.basis];
    let project = |current: &FaceFragment, revision| {
        BodyFace::project_with_inspection_routes(
            &body,
            &wake,
            &plan,
            revision,
            FaceContext::Inspection(current.basis.checked_plot_id.clone()),
            FaceFocus::Contribution {
                role: FaceContributionRole::Inspection,
                node_key: None,
            },
            vec![FaceContribution::from_face(
                FaceContributionRole::Inspection,
                current.clone(),
            )],
            FaceNames {
                body_name: Some("Pete Oakesworth"),
                resident_plots: &[],
            },
            &routes,
        )
        .unwrap()
    };
    let chat_current = project(&chat_fragment, 4);
    let clock_current = project(&clock_fragment, 5);
    let chat_return = project(&chat_fragment, 6);
    assert!(chat_current
        .operator_actions
        .iter()
        .any(|action| action.kind
            == FaceOperatorActionKind::OpenInspection(clock.checked_plot_id.clone())));
    assert!(clock_current
        .operator_actions
        .iter()
        .any(|action| action.kind
            == FaceOperatorActionKind::OpenInspection(chat.checked_plot_id.clone())));
    assert_eq!(
        chat_current.face.basis.wake_id,
        clock_current.face.basis.wake_id
    );
    assert_eq!(chat_return.face.basis.wake_id.as_ref(), Some(&wake.wake_id));
    assert!(chat_return
        .face
        .text
        .iter()
        .any(|text| text.text == "Remember the cabinet label."));
    assert!(clock_current
        .face
        .subjects
        .iter()
        .any(|entry| entry.identity == subject));
    use conduit_std_host::spoken_face_mask::{ReaderCommand, SpokenFaceSession};
    // Supply a fixture-composed contribution to exercise the same Face and
    // Show for an explicit clock request while Chat remains selected.
    let mut conversation = chat_fragment.clone();
    conversation
        .subjects
        .extend(clock_fragment.subjects.clone());
    conversation
        .properties
        .extend(clock_fragment.properties.clone());
    conversation
        .disclosures
        .extend(clock_fragment.disclosures.clone());
    let conversation = project(&conversation, 7);
    let conversation_show = fixture::available_mask_show(&conversation.face);
    let mut conversation_reader =
        SpokenFaceSession::new(conversation.face.clone(), conversation_show.clone()).unwrap();
    conversation_reader
        .command(
            &conversation.face,
            &conversation_show,
            ReaderCommand::Summary,
            1,
        )
        .unwrap();
    let opening = conversation_reader.take_text_readout().unwrap().unwrap();
    assert!(opening.clauses.iter().all(|text| !text.contains("4:00 PM")));
    conversation_reader
        .command(
            &conversation.face,
            &conversation_show,
            ReaderCommand::ReadCurrentTime,
            2,
        )
        .unwrap();
    let requested = conversation_reader.take_text_readout().unwrap().unwrap();
    assert_eq!(requested.clauses, ["It is 4:00 PM."]);
    assert_eq!(
        conversation.face.basis.wake_id,
        chat_current.face.basis.wake_id
    );
    assert!(conversation
        .face
        .actions
        .iter()
        .any(|action| action.identity == conduit_chat::CHAT_SEND_ACTION));

    let clock_show = fixture::available_mask_show(&clock_current.face);
    let mut reader =
        SpokenFaceSession::new(clock_current.face.clone(), clock_show.clone()).unwrap();
    reader
        .command(
            &clock_current.face,
            &clock_show,
            ReaderCommand::ReadCurrentTime,
            1,
        )
        .unwrap();
    let readout = reader.take_text_readout().unwrap().unwrap();
    assert_eq!(readout.clauses, ["It is 4:00 PM."]);

    let event = conduit_tongues::RecognitionEvent::CommittedSegment {
        role: conduit_tongues::TextRole::Recognition,
        segment_id: conduit_tongues::SegmentId("fixture/after-clock".into()),
        text: "What did I just say?".into(),
        words: vec![],
        language: None,
        speaker_id: None,
        confidence: None,
    };
    let message = conduit_tongues::committed_user_message(&event)
        .unwrap()
        .unwrap();
    let encoded = conduit_tongues::encode_committed_user_message(&message).unwrap();
    let show = fixture::available_mask_show(&chat_return.face);
    let reader = SpokenFaceSession::new(chat_return.face.clone(), show.clone()).unwrap();
    let old = fixture::available_mask_show(&chat_current.face);
    assert!(old.validate(&clock_current.face).is_err());
    assert!(old.validate(&chat_return.face).is_err());
    assert!(reader
        .submit_committed_chat(&chat_return.face, &old, &encoded, 1)
        .is_err());
    let old_session = SpokenFaceSession::new(chat_current.face.clone(), old).unwrap();
    assert!(old_session
        .submit_committed_chat(&chat_return.face, &show, &encoded, 1)
        .is_err());
    let action = reader
        .submit_committed_chat(&chat_return.face, &show, &encoded, 1)
        .unwrap();
    action.validate_against(&chat_return.face, &show).unwrap();
    assert_eq!(
        action.arguments[0].value.as_slice(),
        b"What did I just say?"
    );
}
