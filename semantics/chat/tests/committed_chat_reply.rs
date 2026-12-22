use conduit_chat::{
    committed_chat_replies, BodyChatReplySegment, BodyChatRole, ChatFaceConfiguration,
    ChatFaceState, ChatStateRefusal, CHAT_MESSAGE_AUTHOR_PROPERTY, CHAT_REPLY_SEGMENT_PROPERTY,
};
use conduit_face::{Face, FacePropertyValue};

fn chat(capacity: usize) -> ChatFaceState {
    ChatFaceState::new(ChatFaceConfiguration {
        title: "Body Chat".into(),
        history_label: "Conversation".into(),
        input_label: "Message".into(),
        submit_label: "Send".into(),
        status_label: "Body".into(),
        maximum_message_bytes: 256,
        maximum_history_items: capacity,
    })
    .unwrap()
}

fn segment(turn: u64, index: u16, text: &str) -> BodyChatReplySegment {
    BodyChatReplySegment::new(index, text.into(), turn).unwrap()
}

#[test]
fn current_chat_face_retains_authored_reply_identity_and_exact_order() {
    let mut state = chat(4);
    state
        .receive_from(BodyChatRole::Human, b"Introduce yourself.")
        .unwrap();
    let first = segment(1, 0, "I am Pete Oakesworth.");
    state.receive_reply_segment(first.clone()).unwrap();
    let early = state.face().unwrap();
    assert_eq!(committed_chat_replies(&early).unwrap(), vec![first.clone()]);
    assert!(early.properties.iter().any(|property| {
        property.subject == "chat/message/0"
            && property.name == CHAT_MESSAGE_AUTHOR_PROPERTY
            && property.value == FacePropertyValue::Identity("chat/author/human".into())
    }));

    let revision = state.revision();
    for bad in [
        first.clone(),
        segment(1, 2, "Out of order."),
        segment(2, 1, "Missing prefix."),
    ] {
        assert_eq!(
            state.receive_reply_segment(bad),
            Err(ChatStateRefusal::ReplyOutOfOrder)
        );
    }
    assert_eq!(state.revision(), revision);
    let second = segment(1, 1, "I am listening.");
    let third = segment(1, 2, "You can ask another question.");
    state.receive_reply_segment(second.clone()).unwrap();
    state.receive_reply_segment(third.clone()).unwrap();
    let face = serde_json::from_slice::<Face>(&serde_json::to_vec(&state.face().unwrap()).unwrap())
        .unwrap();
    assert_eq!(
        committed_chat_replies(&face).unwrap(),
        vec![first, second, third]
    );

    let next = segment(2, 0, "I am answering you.");
    state.receive_reply_segment(next.clone()).unwrap();
    assert_eq!(
        state.receive_reply_segment(segment(1, 3, "Late.")),
        Err(ChatStateRefusal::ReplyOutOfOrder)
    );
    assert_eq!(
        committed_chat_replies(&state.face().unwrap())
            .unwrap()
            .last(),
        Some(&next)
    );
}

#[test]
fn a_bounded_suffix_is_readable_and_mismatched_visible_text_refuses() {
    let mut state = chat(2);
    for index in 0..3 {
        state
            .receive_reply_segment(segment(1, index, "Exact sentence."))
            .unwrap();
    }
    let mut face = state.face().unwrap();
    assert_eq!(
        committed_chat_replies(&face).unwrap(),
        [
            segment(1, 1, "Exact sentence."),
            segment(1, 2, "Exact sentence.")
        ],
    );
    let subject = face
        .properties
        .iter()
        .find(|property| property.name == CHAT_REPLY_SEGMENT_PROPERTY)
        .unwrap()
        .subject
        .clone();
    face.text
        .iter_mut()
        .find(|item| item.subject == subject)
        .unwrap()
        .text = "Different words.".into();
    assert_eq!(
        committed_chat_replies(&face),
        Err(ChatStateRefusal::InvalidFace)
    );
}

#[test]
fn a_full_speech_segment_uses_the_face_text_row_and_compact_typed_position() {
    let mut state = chat(4);
    let wording = "é".repeat(512);
    let committed = segment(1, 0, &wording);
    assert_eq!(
        state.receive_from(BodyChatRole::Human, wording.as_bytes()),
        Err(ChatStateRefusal::OversizeMessage)
    );
    state.receive_reply_segment(committed.clone()).unwrap();
    let encoded = serde_json::to_vec(&state.face().unwrap()).unwrap();
    let face = serde_json::from_slice::<Face>(&encoded).unwrap();
    assert_eq!(committed_chat_replies(&face).unwrap(), [committed]);
    let position = face
        .properties
        .iter()
        .find(|property| property.name == CHAT_REPLY_SEGMENT_PROPERTY)
        .unwrap();
    assert!(matches!(
        &position.value,
        FacePropertyValue::TypedValue { bytes, .. } if bytes.len() < wording.len()
    ));
}

#[test]
fn reply_cites_the_admitted_human_turn_even_after_its_row_is_evicted() {
    let mut state = chat(2);
    let opening = segment(1, 0, "First sentence.");
    assert_eq!(
        state.receive_reply_for_current_turn(opening.clone()),
        Err(ChatStateRefusal::ReplyOutOfOrder)
    );
    let turn = "tongues/proof/first/turn";
    state
        .receive_committed_human(turn, b"Introduce yourself.")
        .unwrap();
    assert_eq!(
        state.receive_committed_human(turn, b"An altered duplicate."),
        Err(ChatStateRefusal::ReplyOutOfOrder)
    );
    state.receive_reply_for_current_turn(opening).unwrap();
    state
        .receive_reply_for_current_turn(segment(1, 1, "Second sentence."))
        .unwrap();
    let face = state.face().unwrap();
    assert!(!face
        .subjects
        .iter()
        .any(|subject| subject.identity == "chat/message/0"));
    for reply in ["chat/reply/1/0", "chat/reply/1/1"] {
        assert!(face.properties.iter().any(|property| {
            property.subject == reply
                && property.name == "chat/reply-to-turn"
                && property.value == FacePropertyValue::Identity(turn.into())
        }));
    }
}

#[test]
fn closing_a_body_reply_records_its_turn_and_allows_a_later_admitted_human() {
    let mut state = chat(6);
    let first = "tongues/proof/first/turn";
    assert_eq!(
        state.finish_body_reply_stream(),
        Err(ChatStateRefusal::ReplyOutOfOrder)
    );
    state
        .receive_committed_human(first, b"Introduce yourself.")
        .unwrap();
    state
        .receive_reply_for_current_turn(segment(1, 0, "Pete Oakesworth."))
        .unwrap();
    state.finish_body_reply_stream().unwrap();
    let face = state.face().unwrap();
    assert!(face.properties.iter().any(|property| {
        property.name == conduit_chat::CHAT_CLOSED_BODY_REPLY_TURN_PROPERTY
            && property.value == FacePropertyValue::Identity(first.into())
    }));
    assert_eq!(
        state.receive_reply_for_current_turn(segment(1, 1, "Late sentence.")),
        Err(ChatStateRefusal::ReplyOutOfOrder)
    );
    state
        .receive_committed_human("tongues/proof/next/turn", b"What are you doing?")
        .unwrap();
    state
        .receive_reply_for_current_turn(segment(2, 0, "I am answering you."))
        .unwrap();
    let next = state.face().unwrap();
    assert!(next.revision > face.revision);
    assert!(!next
        .properties
        .iter()
        .any(|property| property.name == conduit_chat::CHAT_CLOSED_BODY_REPLY_TURN_PROPERTY));
    assert_eq!(committed_chat_replies(&next).unwrap().len(), 2);
}

#[test]
fn resident_chat_fragment_preserves_the_action_and_authored_reply() {
    use conduit_chat::{ChatConnectionState, CHAT_SEND_ACTION};
    use conduit_face::{FaceContributionBasis, FaceRole};

    let mut state = chat(4);
    state
        .set_connection(ChatConnectionState::Connected)
        .unwrap();
    state
        .receive_committed_human("recognition/1", b"Introduce yourself.")
        .unwrap();
    state
        .receive_reply_for_current_turn(segment(1, 0, "I am Pete Oakesworth."))
        .unwrap();
    state.finish_body_reply_stream().unwrap();

    let basis = FaceContributionBasis {
        checked_plot_id: "checked/chat".into(),
        plan_id: "plan/body".into(),
        active_play_id: "play/body".into(),
        required_interaction_context: None,
    };
    let fragment = state.face_fragment(basis.clone()).unwrap();
    let standalone = state.face().unwrap();
    assert_eq!(fragment.basis, basis);
    assert_eq!(fragment.actions, standalone.actions);
    assert_eq!(fragment.actions[0].identity, CHAT_SEND_ACTION);
    assert_eq!(fragment.properties, standalone.properties);
    assert_eq!(fragment.text, standalone.text);
    assert!(fragment
        .subjects
        .iter()
        .all(|subject| subject.role != FaceRole::Body));
}

#[test]
fn late_or_early_segments_cannot_be_rebound_to_a_different_human() {
    let mut state = chat(1);
    state
        .receive_committed_human("first", b"Who are you?")
        .unwrap();
    state
        .receive_reply_for_current_turn(segment(1, 0, "Pete."))
        .unwrap();
    let pending = state.face().unwrap();
    assert_eq!(
        state.receive_committed_human("second", b"Hello?"),
        Err(ChatStateRefusal::ReplyOutOfOrder)
    );
    assert_eq!(
        state.receive_reply_for_current_turn(segment(2, 0, "Early.")),
        Err(ChatStateRefusal::ReplyOutOfOrder)
    );
    assert_eq!(state.face().unwrap(), pending);
    state.finish_body_reply_stream().unwrap();
    state.receive_committed_human("second", b"Hello?").unwrap();
    let next = state.face().unwrap();
    assert_eq!(
        state.receive_reply_for_current_turn(segment(1, 1, "Late.")),
        Err(ChatStateRefusal::ReplyOutOfOrder)
    );
    assert_eq!(
        state.receive_reply_segment(segment(2, 0, "Unbound.")),
        Err(ChatStateRefusal::ReplyOutOfOrder)
    );
    assert_eq!(state.face().unwrap(), next);
    state
        .receive_reply_for_current_turn(segment(2, 0, "Hello."))
        .unwrap();
    assert_eq!(
        committed_chat_replies(&state.face().unwrap()).unwrap(),
        vec![segment(2, 0, "Hello.")]
    );
}

#[test]
fn targeted_projection_refuses_ambiguous_or_split_turn_citations() {
    use conduit_chat::{committed_chat_replies_for_turn as project, CHAT_REPLY_TO_TURN_PROPERTY};
    let mut state = chat(8);
    state.receive_committed_human("turn/a", b"A").unwrap();
    state
        .receive_reply_for_current_turn(segment(1, 0, "A."))
        .unwrap();
    state.finish_body_reply_stream().unwrap();
    state.receive_committed_human("turn/b", b"B").unwrap();
    let first = segment(2, 0, "B.");
    let second = segment(2, 1, "C.");
    for item in [first.clone(), second.clone()] {
        state.receive_reply_for_current_turn(item).unwrap();
    }
    let face = state.face().unwrap();
    assert_eq!(project(&face, "turn/b").unwrap(), [first, second]);
    assert!(project(&face, "turn/new").unwrap().is_empty());
    assert_eq!(project(&face, ""), Err(ChatStateRefusal::MalformedMessage));
    let citation = |subject: &str| {
        face.properties
            .iter()
            .position(|p| p.subject == subject && p.name == CHAT_REPLY_TO_TURN_PROPERTY)
            .unwrap()
    };
    let last = citation("chat/reply/2/1");
    for index in [last, citation("chat/reply/1/0")] {
        let mut changed = face.clone();
        changed.properties[index].value =
            FacePropertyValue::Identity(if index == last { "turn/c" } else { "turn/b" }.into());
        assert_eq!(
            project(&changed, "turn/b"),
            Err(ChatStateRefusal::InvalidFace)
        );
    }
    let mut duplicate = face.clone();
    duplicate.properties.push(face.properties[last].clone());
    assert_eq!(
        project(&duplicate, "turn/b"),
        Err(ChatStateRefusal::InvalidFace)
    );
    let mut missing = face;
    missing.properties.remove(last);
    assert_eq!(
        project(&missing, "turn/b"),
        Err(ChatStateRefusal::InvalidFace)
    );
}

#[test]
fn late_evidence_targets_only_the_unique_retained_human_turn() {
    use conduit_chat::committed_human_subject as locate;
    let mut state = chat(4);
    state
        .receive_committed_human("first", b"Same words")
        .unwrap();
    state
        .receive_reply_for_current_turn(segment(1, 0, "Same words"))
        .unwrap();
    state.finish_body_reply_stream().unwrap();
    state
        .receive_committed_human("second", b"Same words")
        .unwrap();
    let face = state.face().unwrap();
    assert_eq!(
        locate(&face, "first").unwrap().unwrap().identity,
        "chat/message/0"
    );
    assert_ne!(
        locate(&face, "first").unwrap(),
        locate(&face, "second").unwrap()
    );
    assert_eq!(locate(&face, "third").unwrap(), None);
    assert_eq!(locate(&face, ""), Err(ChatStateRefusal::MalformedMessage));
    state
        .receive_reply_for_current_turn(segment(2, 0, "Same words"))
        .unwrap();
    state.finish_body_reply_stream().unwrap();
    state
        .receive_committed_human("third", b"Same words")
        .unwrap();
    let evicted = state.face().unwrap();
    assert_eq!(locate(&evicted, "first").unwrap(), None);
    assert!(locate(&evicted, "second").unwrap().is_some());
}

#[test]
fn repeated_nonconsecutive_turn_identity_is_ambiguous() {
    let mut state = chat(8);
    for (i, id) in ["first", "second", "first"].into_iter().enumerate() {
        state.receive_committed_human(id, b"Question").unwrap();
        state
            .receive_reply_for_current_turn(segment(i as u64 + 1, 0, "Answer"))
            .unwrap();
        state.finish_body_reply_stream().unwrap();
    }
    assert_eq!(
        conduit_chat::committed_human_subject(&state.face().unwrap(), "first"),
        Err(ChatStateRefusal::InvalidFace)
    );
}

#[test]
fn structurally_valid_body_row_cannot_claim_a_human_turn() {
    let mut state = chat(2);
    state
        .receive_committed_human("turn/a", b"Question")
        .unwrap();
    let mut face = state.face().unwrap();
    let author = face
        .properties
        .iter_mut()
        .find(|item| item.name == CHAT_MESSAGE_AUTHOR_PROPERTY)
        .unwrap();
    author.value = FacePropertyValue::Identity("chat/author/body".into());
    let changed = Face::new_with_semantics(
        face.revision,
        face.basis,
        face.subjects,
        face.relationships,
        face.properties,
        face.text,
        face.actions,
        face.disclosures,
    )
    .unwrap();
    changed.validate().unwrap();
    assert_eq!(
        conduit_chat::committed_human_subject(&changed, "turn/a"),
        Err(ChatStateRefusal::InvalidFace)
    );
}

#[test]
fn private_label_requires_fresh_face_and_never_mutates_shared_history() {
    use conduit_chat::{committed_human_subject as row, prepare_private_human_face as project};
    let mut state = chat(3);
    let previous = state.face().unwrap();
    state.receive_committed_human("a", b"Question").unwrap();
    let source = state.face().unwrap();
    let next = source.revision + 1;
    let prepare = |label: Option<&str>| project(&source, &source.identity, "a", label, next);
    assert_eq!(prepare(None).unwrap(), None);
    assert_eq!(
        project(&source, &source.identity, "absent", Some("Alex"), next).unwrap(),
        None
    );
    for bad in [
        "",
        "  ",
        "line\nbreak",
        &"x".repeat(conduit_face::MAX_FACE_TEXT_BYTES + 1),
    ] {
        assert_eq!(prepare(Some(bad)), Err(ChatStateRefusal::InvalidFace));
    }
    assert_eq!(
        project(&source, &previous.identity, "a", Some("Alex"), next),
        Err(ChatStateRefusal::InvalidFace)
    );
    assert_eq!(
        project(
            &source,
            &source.identity,
            "a",
            Some("Alex"),
            source.revision
        ),
        Err(ChatStateRefusal::InvalidFace)
    );
    let view = prepare(Some("Renée")).unwrap().unwrap();
    view.validate().unwrap();
    assert_eq!(row(&view, "a").unwrap().unwrap().name, "Renée");
    assert_eq!(row(&source, "a").unwrap().unwrap().name, "Human");
    assert_eq!(source, state.face().unwrap());
    assert_eq!(view.text, source.text);
    assert_eq!(view.actions, source.actions);
    assert_eq!(view.basis, source.basis);
    assert_eq!(view.revision, next);
    assert_ne!(view.identity, source.identity);
}

#[test]
fn shared_successor_advances_only_when_needed_and_cannot_wrap() {
    use conduit_chat::prepare_shared_chat_successor as restore;
    let mut state = chat(3);
    let old = state.face().unwrap();
    state.receive_committed_human("a", b"Question").unwrap();
    let source = state.face().unwrap();
    let current = |last| restore(&source, &source.identity, last);
    assert_eq!(current(old.revision).unwrap(), source);
    for last in [source.revision, source.revision + 1] {
        let restored = current(last).unwrap();
        restored.validate().unwrap();
        assert_eq!(restored.revision, last + 1);
        assert_ne!(restored.identity, source.identity);
        let mut expected = source.clone();
        expected.revision = last + 1;
        expected.reseal_prepared().unwrap();
        assert_eq!(restored, expected);
    }
    assert_eq!(current(u64::MAX), Err(ChatStateRefusal::InvalidFace));
    assert_eq!(
        restore(&source, &old.identity, source.revision),
        Err(ChatStateRefusal::InvalidFace)
    );
}

#[test]
fn private_turns_follow_fresh_approvals_even_when_words_are_identical() {
    use conduit_chat::{committed_human_subject as row, prepare_private_human_turns as project};
    let mut state = chat(8);
    for (index, turn) in ["one", "two", "three"].into_iter().enumerate() {
        state.receive_committed_human(turn, b"Same words").unwrap();
        state
            .receive_reply_for_current_turn(segment(index as u64 + 1, 0, "Same words"))
            .unwrap();
        state.finish_body_reply_stream().unwrap();
    }
    let source = state.face().unwrap();
    let next = source.revision + 1;
    let prepare =
        |names: &[(&str, &str)], revision| project(&source, &source.identity, names, revision);
    let both = prepare(&[("two", "Sam"), ("one", "Alex"), ("three", "Alex")], next)
        .unwrap()
        .unwrap();
    let after = prepare(&[("missing", "Alex"), ("two", "Sam")], next + 1)
        .unwrap()
        .unwrap();
    for (turn, before, remaining) in [
        ("one", "Alex", "Human"),
        ("two", "Sam", "Sam"),
        ("three", "Alex", "Human"),
    ] {
        assert_eq!(row(&both, turn).unwrap().unwrap().name, before);
        assert_eq!(row(&after, turn).unwrap().unwrap().name, remaining);
    }
    assert_eq!(after.text, source.text);
    assert_eq!(source, state.face().unwrap());
    assert_eq!(prepare(&[("missing", "Alex")], next).unwrap(), None);
    for names in [
        [("one", "Alex"), ("one", "Sam")],
        [("one", "Alex"), ("one", "Alex")],
        [("one", "Alex"), ("two", "")],
    ] {
        assert_eq!(prepare(&names, next), Err(ChatStateRefusal::InvalidFace));
    }
}

#[test]
fn named_view_cannot_be_reused_as_shared_even_with_its_own_identity() {
    use conduit_chat::{
        prepare_private_human_turns as project, prepare_shared_chat_successor as restore,
    };
    let mut state = chat(8);
    for (index, turn) in ["withdrawn", "remaining"].into_iter().enumerate() {
        state.receive_committed_human(turn, b"Hello").unwrap();
        state
            .receive_reply_for_current_turn(segment(index as u64 + 1, 0, "Hello"))
            .unwrap();
        state.finish_body_reply_stream().unwrap();
    }
    let shared = state.face().unwrap();
    let named = project(
        &shared,
        &shared.identity,
        &[("withdrawn", "Alex")],
        shared.revision + 1,
    )
    .unwrap()
    .unwrap();
    // Valid Face integrity and a matching expected ID alone do not prove
    // the input is the canonical shared transcript.
    named.validate().unwrap();
    assert_eq!(
        project(
            &named,
            &named.identity,
            &[("remaining", "Sam")],
            named.revision + 1
        ),
        Err(ChatStateRefusal::InvalidFace)
    );
    assert_eq!(
        restore(&named, &named.identity, named.revision),
        Err(ChatStateRefusal::InvalidFace)
    );
    let restored = restore(&shared, &shared.identity, named.revision).unwrap();
    assert_eq!(restored.subjects, shared.subjects);
    assert!(project(
        &restored,
        &restored.identity,
        &[("remaining", "Sam")],
        restored.revision + 1
    )
    .unwrap()
    .is_some());
}

#[test]
fn only_one_history_identity_can_close_a_reply() {
    use conduit_chat::{closed_chat_reply_turn, CHAT_CLOSED_BODY_REPLY_TURN_PROPERTY};
    let mut state = chat(4);
    state
        .receive_committed_human("turn/current", b"Hello")
        .unwrap();
    assert_eq!(closed_chat_reply_turn(&state.face().unwrap()), Ok(None));
    state.finish_body_reply_stream().unwrap();
    let face = state.face().unwrap();
    assert_eq!(closed_chat_reply_turn(&face), Ok(Some("turn/current")));
    let i = face
        .properties
        .iter()
        .position(|p| p.name == CHAT_CLOSED_BODY_REPLY_TURN_PROPERTY)
        .unwrap();
    for mutation in 0..4 {
        let mut bad = face.clone();
        match mutation {
            0 => bad.properties.push(face.properties[i].clone()),
            1 => bad.properties[i].subject = "chat/document".into(),
            2 => bad.properties[i].value = FacePropertyValue::Text("turn/current".into()),
            _ => bad.properties[i].value = FacePropertyValue::Identity(String::new()),
        }
        assert_eq!(
            closed_chat_reply_turn(&bad),
            Err(ChatStateRefusal::InvalidFace)
        );
    }
}

#[test]
fn pending_turn_survives_history_eviction_without_claiming_reconnection() {
    use conduit_chat::{
        chat_reply_state, ChatConnectionState, ChatReplyState,
        CHAT_PENDING_BODY_REPLY_TURN_PROPERTY,
    };
    let mut state = chat(2);
    state
        .set_connection(ChatConnectionState::Connected)
        .unwrap();
    assert_eq!(chat_reply_state(&state.face().unwrap()), Ok(None));
    let id = "turn/first";
    state.receive_committed_human(id, b"Question").unwrap();
    for index in 0..3 {
        let face = state.face().unwrap();
        assert_eq!(
            chat_reply_state(&face),
            Ok(Some(ChatReplyState::Pending(id)))
        );
        assert!(face
            .text
            .iter()
            .any(|t| t.subject == "chat/status" && t.text == "Reply pending"));
        assert!(!face.actions[0].availability.is_available());
        state
            .receive_reply_for_current_turn(segment(1, index, "Reply."))
            .unwrap();
    }
    let pending = state.face().unwrap();
    assert!(!pending.text.iter().any(|t| t.text == "Question"));
    assert_eq!(
        chat_reply_state(&pending),
        Ok(Some(ChatReplyState::Pending(id)))
    );
    state.finish_body_reply_stream().unwrap();
    let mut closed = state.face().unwrap();
    assert_eq!(
        chat_reply_state(&closed),
        Ok(Some(ChatReplyState::Closed(id)))
    );
    assert!(closed.actions[0].availability.is_available());
    closed.properties.push(
        pending
            .properties
            .into_iter()
            .find(|p| p.name == CHAT_PENDING_BODY_REPLY_TURN_PROPERTY)
            .unwrap(),
    );
    assert_eq!(
        chat_reply_state(&closed),
        Err(ChatStateRefusal::InvalidFace)
    );
    state.receive_committed_human("turn/next", b"Next").unwrap();
    assert_eq!(
        chat_reply_state(&state.face().unwrap()),
        Ok(Some(ChatReplyState::Pending("turn/next")))
    );
}

#[test]
fn surface_successor_replaces_only_currently_approved_labels() {
    use conduit_chat::{committed_human_subject as row, prepare_chat_surface_successor as next};
    let mut state = chat(8);
    for (index, turn) in ["one", "two"].into_iter().enumerate() {
        state.receive_committed_human(turn, b"Same words").unwrap();
        state
            .receive_reply_for_current_turn(segment(index as u64 + 1, 0, "Reply"))
            .unwrap();
        state.finish_body_reply_stream().unwrap();
    }
    let shared = state.face().unwrap();
    let project =
        |last, approvals: &[(&str, &str)]| next(&shared, &shared.identity, last, approvals);
    let both = project(0, &[("one", "Alex"), ("two", "Sam")]).unwrap();
    assert_eq!(both.revision, shared.revision + 1);
    let corrected = project(both.revision + 2, &[("two", "Robin")]).unwrap();
    assert_eq!(corrected.revision, both.revision + 3);
    assert_eq!(row(&corrected, "one").unwrap().unwrap().name, "Human");
    assert_eq!(row(&corrected, "two").unwrap().unwrap().name, "Robin");
    assert_eq!(corrected.text, shared.text);
    let cleared = project(corrected.revision, &[]).unwrap();
    assert_eq!(
        cleared,
        project(corrected.revision, &[("absent", "Sam")]).unwrap()
    );
    assert_eq!(row(&cleared, "two").unwrap().unwrap().name, "Human");
    assert_eq!(cleared.revision, corrected.revision + 1);
    assert_eq!(state.face().unwrap(), shared);
    assert!(next(&both, &both.identity, both.revision, &[]).is_err());
    assert!(next(&shared, &both.identity, both.revision, &[]).is_err());
    assert!(project(u64::MAX, &[]).is_err());
    assert!(project(u64::MAX, &[("one", "Alex")]).is_err());
    assert!(project(both.revision, &[("one", "Alex"), ("one", "Sam")]).is_err());
}
