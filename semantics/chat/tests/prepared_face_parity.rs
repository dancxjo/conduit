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
