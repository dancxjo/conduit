//! Text consumption advances the Mask without inventing audio evidence.
use super::*;
use crate::spoken_face_mask::{available_mask_show, SpokenDelivery};
use conduit_chat::{ChatFaceConfiguration, ChatFaceState};

#[test]
fn readout_advances_across_refresh_and_never_acknowledges_pcm() {
    let mut chat = ChatFaceState::new(ChatFaceConfiguration {
        title: "Chat".into(),
        history_label: "History".into(),
        input_label: "Message".into(),
        submit_label: "Send".into(),
        status_label: "Connection".into(),
        maximum_history_items: 16,
        maximum_message_bytes: 256,
    })
    .unwrap();
    let face = chat.face().unwrap();
    let mut reader = SpokenFaceSession::new(face.clone(), available_mask_show(&face)).unwrap();
    for (turn, index, words) in [
        (1, 0, "My name is Pete Oakesworth."),
        (1, 1, "I can hear you."),
        (1, 2, "I am listening."),
        (2, 0, "It is eight o'clock."),
    ] {
        chat.receive_reply_segment(BodyChatReplySegment::new(index, words.into(), turn).unwrap())
            .unwrap();
        let face = chat.face().unwrap();
        let show = available_mask_show(&face);
        reader.refresh_silently(face.clone(), show.clone()).unwrap();
        let position = ChatReplyPosition { turn, index };
        assert_eq!(
            reader.begin_next_body_reply(&face, &show).unwrap(),
            Some(position)
        );
        assert_eq!(
            reader.take_text_readout().unwrap().unwrap().clauses,
            [words]
        );
        assert!(reader.take_text_readout().unwrap().is_none());
        assert!(reader.next_segment().unwrap().is_none());
        assert!(reader.acknowledge(SpokenDelivery::Cancelled).is_err());
        assert_eq!(reader.begin_next_body_reply(&face, &show).unwrap(), None);
        assert_eq!(
            reader.begin_body_reply(&face, &show, position),
            Err(SpokenFaceRefusal::ChatReplyOutOfOrder)
        );
    }
}

#[test]
fn fresh_mask_waits_for_the_admitted_turn_and_skips_retained_history() {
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
    let segment =
        |turn, index, words: &str| BodyChatReplySegment::new(index, words.into(), turn).unwrap();
    chat.receive_committed_human("turn/old", b"First").unwrap();
    chat.receive_reply_for_current_turn(segment(1, 0, "Earlier."))
        .unwrap();
    chat.finish_body_reply_stream().unwrap();
    chat.receive_committed_human("turn/current", b"Second")
        .unwrap();
    let face = chat.face().unwrap();
    let show = available_mask_show(&face);
    let mut reader = SpokenFaceSession::new(face.clone(), show.clone()).unwrap();
    assert_eq!(
        reader
            .begin_next_body_reply_for_turn(&face, &show, "turn/current")
            .unwrap(),
        None
    );
    for (index, words) in [(0, "Current."), (1, "Still current.")] {
        chat.receive_reply_for_current_turn(segment(2, index, words))
            .unwrap();
        let face = chat.face().unwrap();
        let show = available_mask_show(&face);
        reader.refresh_silently(face.clone(), show.clone()).unwrap();
        assert_eq!(
            reader
                .begin_next_body_reply_for_turn(&face, &show, "turn/current")
                .unwrap(),
            Some(ChatReplyPosition { turn: 2, index })
        );
        assert_eq!(
            reader.begin_next_body_reply_for_turn(&face, &show, "turn/current"),
            Err(SpokenFaceRefusal::SpeechPressure)
        );
        assert_eq!(
            reader.take_text_readout().unwrap().unwrap().clauses,
            [words]
        );
        assert_eq!(
            reader
                .begin_next_body_reply_for_turn(&face, &show, "turn/current")
                .unwrap(),
            None
        );
    }
}

#[test]
fn closed_reply_drains_only_after_its_exact_rows_and_never_retries_cancellation() {
    use super::SpokenReplyProgress::*;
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
    let id = "turn/current";
    chat.receive_committed_human(id, b"Hello").unwrap();
    let open = chat.face().unwrap();
    let opening = available_mask_show(&open);
    let mut reader = SpokenFaceSession::new(open.clone(), opening.clone()).unwrap();
    assert_eq!(
        reader.poll_body_reply_for_turn(&open, &opening, id),
        Ok(Waiting)
    );
    for (index, text) in [(0, "One."), (1, "Two.")] {
        chat.receive_reply_for_current_turn(
            BodyChatReplySegment::new(index, text.into(), 1).unwrap(),
        )
        .unwrap();
    }
    chat.finish_body_reply_stream().unwrap();
    let face = chat.face().unwrap();
    let show = available_mask_show(&face);
    reader.refresh_silently(face.clone(), show.clone()).unwrap();
    assert!(reader
        .poll_body_reply_for_turn(&open, &opening, id)
        .is_err());
    assert_eq!(
        reader.poll_body_reply_for_turn(&face, &show, "turn/other"),
        Ok(Waiting)
    );
    for index in 0..2 {
        assert_eq!(
            reader.poll_body_reply_for_turn(&face, &show, id),
            Ok(Segment(ChatReplyPosition { turn: 1, index }))
        );
        assert_eq!(
            reader.poll_body_reply_for_turn(&face, &show, id),
            Err(SpokenFaceRefusal::SpeechPressure)
        );
        reader.take_text_readout().unwrap().unwrap();
    }
    assert_eq!(
        reader.poll_body_reply_for_turn(&face, &show, id),
        Ok(SourceClosed)
    );
    let mut cancelled = SpokenFaceSession::new(face.clone(), show.clone()).unwrap();
    let first = ChatReplyPosition { turn: 1, index: 0 };
    assert_eq!(
        cancelled.poll_body_reply_for_turn(&face, &show, id),
        Ok(Segment(first))
    );
    cancelled.next_segment().unwrap().unwrap();
    cancelled.acknowledge(SpokenDelivery::Cancelled).unwrap();
    assert_eq!(
        cancelled.poll_body_reply_for_turn(&face, &show, id),
        Ok(Interrupted(first))
    );
}
