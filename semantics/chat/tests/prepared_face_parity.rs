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
