use super::*;
use conduit_chat::{BodyChatReplySegment, ChatFaceConfiguration, ChatFaceState};

fn chat() -> ChatFaceState {
    let mut chat = ChatFaceState::new(ChatFaceConfiguration {
        title: "Chat".into(),
        history_label: "History".into(),
        input_label: "Message".into(),
        submit_label: "Send".into(),
        status_label: "Connection".into(),
        maximum_history_items: 8,
        maximum_message_bytes: 256,
    })
    .unwrap();
    chat.receive_committed_human("turn/current", b"Question")
        .unwrap();
    chat
}
fn append(chat: &mut ChatFaceState, index: u16, words: &str) {
    chat.receive_reply_for_current_turn(BodyChatReplySegment::new(index, words.into(), 1).unwrap())
        .unwrap();
}

#[test]
fn every_successor_on_one_show_can_overlap_but_never_overtake_its_predecessor() {
    let mut chat = chat();
    for (i, text) in ["First.", "Second.", "Third."].into_iter().enumerate() {
        append(&mut chat, i as u16, text);
    }
    let face = chat.face().unwrap();
    let show = common::available_mask_show(&face);
    let mut window =
        SpokenReplyWindow::new(face.clone(), show.clone(), "turn/current", 64).unwrap();
    let mut packet = window.dispatch(&face, &show).unwrap().unwrap();
    assert_eq!(packet.segment.text, "First.");
    for words in ["Second.", "Third."] {
        let next = window.preview(&face, &show).unwrap().unwrap();
        assert_eq!(next.segment.text, words);
        assert_eq!(window.preview(&face, &show).unwrap(), None);
        assert_eq!(
            window.dispatch(&face, &show),
            Err(SpokenFaceRefusal::SpeechPressure)
        );
        assert_eq!(
            window.acknowledge(SpokenDelivery::Completed(receipt(&next))),
            Err(SpokenFaceRefusal::SpeechReceipt)
        );
        let done = window
            .acknowledge(SpokenDelivery::Completed(receipt(&packet)))
            .unwrap()
            .unwrap();
        assert_eq!(done.chat_reply, packet.chat_reply);
        packet = window.dispatch(&face, &show).unwrap().unwrap();
        assert_eq!(packet, next);
    }
    assert_eq!(window.preview(&face, &show).unwrap(), None);
    window
        .acknowledge(SpokenDelivery::Completed(receipt(&packet)))
        .unwrap()
        .unwrap();
    assert_eq!(window.dispatch(&face, &show).unwrap(), None);
}
