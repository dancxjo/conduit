use super::{chat, segment, ChatStateRefusal};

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
