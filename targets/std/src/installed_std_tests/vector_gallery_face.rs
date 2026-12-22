//! A synthetic binding, separate from enrollment. Inspect actual graphical
//! commands after the search Play, without exposing labels to spoken output.
use conduit_chat::{
    committed_chat_replies, prepare_private_human_face, BodyChatReplySegment,
    ChatFaceConfiguration, ChatFaceState,
};
use conduit_face::{Face, GraphicsCommandKind};
use conduitos::native_face_scene::NativeFaceScene;

fn headings(face: Face) -> Vec<String> {
    let scene = NativeFaceScene::prepare(face, 1280, 800).unwrap();
    let mut text = Vec::new();
    for page in 0..scene.pages() {
        let frame = scene.frame_at_page(page).unwrap();
        for command in frame.scene.commands() {
            if command.kind == GraphicsCommandKind::Text {
                text.push(command.payload().to_owned());
            }
        }
    }
    text
}

pub(super) fn verify(eligible: bool, withdrawn: bool, other_binding: bool) {
    let mut chat = ChatFaceState::new(ChatFaceConfiguration {
        title: "Chat".into(),
        history_label: "History".into(),
        input_label: "Message".into(),
        submit_label: "Send".into(),
        status_label: "Status".into(),
        maximum_message_bytes: 256,
        maximum_history_items: 4,
    })
    .unwrap();
    let turn = "synthetic/turn/one";
    chat.receive_committed_human(turn, b"First question")
        .unwrap();
    chat.receive_reply_for_current_turn(
        BodyChatReplySegment::new(0, "A reply.".into(), 1).unwrap(),
    )
    .unwrap();
    chat.finish_body_reply_stream().unwrap();
    chat.receive_committed_human("synthetic/turn/two", b"Second question")
        .unwrap();
    let shared = chat.face().unwrap();
    let project = |allow: bool| {
        prepare_private_human_face(
            &shared,
            &shared.identity,
            turn,
            allow.then_some("Alex"),
            shared.revision + 1,
        )
        .unwrap()
    };
    let private = project(eligible).unwrap();
    assert_ne!(private.identity, shared.identity);
    assert_eq!(private.text, shared.text);
    assert_eq!(private.properties, shared.properties);
    assert_eq!(
        committed_chat_replies(&private).unwrap(),
        committed_chat_replies(&shared).unwrap()
    );
    let rows = headings(private);
    let name = rows
        .iter()
        .position(|s| s == "Alex")
        .expect("private heading");
    assert_eq!(rows[name + 1], "First question");
    assert_eq!(rows.iter().filter(|s| s.as_str() == "Alex").count(), 1);
    for denied in [withdrawn, other_binding] {
        let view = project(denied).unwrap_or_else(|| shared.clone());
        assert_eq!(view, shared);
        let rows = headings(view);
        assert!(!rows.iter().any(|s| s.contains("Alex")));
        assert!(rows.iter().any(|s| s == "Second question"));
    }
    assert_eq!(shared, chat.face().unwrap());
}
