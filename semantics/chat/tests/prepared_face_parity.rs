use conduit_chat::{ChatConnectionState, ChatFaceConfiguration, ChatFaceState, PreparedChatFace};

#[test]
fn prepared_and_owned_chat_faces_match_across_history_rollover() {
    let configuration = ChatFaceConfiguration {
        title: "Chat".into(),
        history_label: "Conversation".into(),
        input_label: "Message".into(),
        submit_label: "Send".into(),
        status_label: "Body".into(),
        maximum_message_bytes: 128,
        maximum_history_items: 2,
    };
    let mut state = ChatFaceState::new(configuration.clone()).unwrap();
    let mut prepared = PreparedChatFace::new(configuration).unwrap();
    assert_eq!(&state.face().unwrap(), prepared.project(&state).unwrap());
    for connection in [
        ChatConnectionState::Connected,
        ChatConnectionState::Disconnected,
    ] {
        state.set_connection(connection).unwrap();
        for text in ["first", "a longer second", "third replaces first"] {
            state.receive(text.as_bytes()).unwrap();
            assert_eq!(&state.face().unwrap(), prepared.project(&state).unwrap());
        }
    }
}

#[test]
fn committed_authorship_survives_projection_without_guessing_from_text() {
    use conduit_chat::{
        BodyChatHistoryItem, BodyChatMessage, BodyChatRole, BodyChatRoleForm,
        CHAT_MESSAGE_AUTHOR_ROLE,
    };
    use conduit_face::FacePropertyValue;

    let config = ChatFaceConfiguration {
        title: "Chat".into(),
        history_label: "Conversation".into(),
        input_label: "Message".into(),
        submit_label: "Send".into(),
        status_label: "Body".into(),
        maximum_message_bytes: 128,
        maximum_history_items: 2,
    };
    let mut state = ChatFaceState::new(config.clone()).unwrap();
    let mut prepared = PreparedChatFace::new(config).unwrap();
    for author in [BodyChatRole::Human, BodyChatRole::Body] {
        let entry = BodyChatHistoryItem::new(
            author,
            BodyChatMessage::new("Same wording.".into()).unwrap(),
        )
        .unwrap();
        state.receive_authored(&entry).unwrap();
    }
    let face = prepared.project(&state).unwrap();
    assert_eq!(face, &state.face().unwrap());
    let authors: Vec<_> = face
        .properties
        .iter()
        .filter(|property| property.name == CHAT_MESSAGE_AUTHOR_ROLE)
        .map(|property| (property.subject.as_str(), &property.value))
        .collect();
    assert_eq!(
        authors,
        [
            (
                "chat/message/0",
                &FacePropertyValue::Count(u64::from(
                    BodyChatRoleForm::encode(BodyChatRole::Human)[0]
                ))
            ),
            (
                "chat/message/1",
                &FacePropertyValue::Count(u64::from(
                    BodyChatRoleForm::encode(BodyChatRole::Body)[0]
                ))
            ),
        ]
    );

    state.receive(b"Same wording.").unwrap();
    let face = prepared.project(&state).unwrap();
    assert_eq!(face, &state.face().unwrap());
    let mut authors = face
        .properties
        .iter()
        .filter(|property| property.name == CHAT_MESSAGE_AUTHOR_ROLE);
    assert_eq!(authors.next().unwrap().subject, "chat/message/1");
    assert!(authors.next().is_none());
}

#[cfg(feature = "plot-catalog")]
#[test]
fn committed_reply_segments_are_visible_in_order_while_the_reply_continues() {
    use conduit_chat::{CHAT_REPLY_SEQUENCE, CHAT_REPLY_STREAM};
    use conduit_face::FacePropertyValue;

    let config = ChatFaceConfiguration {
        title: "Chat".into(),
        history_label: "Conversation".into(),
        input_label: "Message".into(),
        submit_label: "Send".into(),
        status_label: "Body".into(),
        maximum_message_bytes: 256,
        maximum_history_items: 3,
    };
    let mut state = ChatFaceState::new(config.clone()).unwrap();
    let mut prepared = PreparedChatFace::new(config).unwrap();
    let first = br#"{"stream_identity":"reply/7","sequence":0,"text":"First. \u001b","reason":"tongues-boundary"}"#;
    let third =
        br#"{"stream_identity":"reply/7","sequence":2,"text":"Third.","reason":"final-flush"}"#;
    state.receive_reply_envelope(first).unwrap();
    let initial = prepared.project(&state).unwrap().clone();
    assert!(initial.text.iter().any(|row| row.text == "First. \u{1b}"));
    assert!(state.receive_reply_envelope(first).is_err());
    assert!(state.receive_reply_envelope(third).is_err());
    assert_eq!(prepared.project(&state).unwrap(), &initial);

    let body = "L".repeat(1024);
    let second = format!(
        r#"{{"stream_identity":"reply/7","sequence":1,"text":"{body}","reason":"tongues-boundary"}}"#
    );
    state.receive_reply_envelope(second.as_bytes()).unwrap();
    state.receive_reply_envelope(third).unwrap();
    let face = prepared.project(&state).unwrap();
    assert_eq!(face, &state.face().unwrap());
    let segments: Vec<_> = face
        .properties
        .iter()
        .filter(|fact| fact.name == CHAT_REPLY_SEQUENCE)
        .map(|fact| fact.value.clone())
        .collect();
    assert_eq!(segments, [0, 1, 2].map(FacePropertyValue::Count));
    assert_eq!(
        face.properties
            .iter()
            .filter(|fact| {
                fact.name == CHAT_REPLY_STREAM
                    && fact.value == FacePropertyValue::Text("reply/7".into())
            })
            .count(),
        3
    );
    assert!(face.text.iter().any(|row| row.text == body));
}
