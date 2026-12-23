use super::*;
use crate::spoken_face_mask::tests::{common, fixture_batch_receipt as receipt};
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
    assert_eq!(packet.segments[0].segment.text, "First.");
    for words in ["Second.", "Third."] {
        let next = window.preview(&face, &show).unwrap().unwrap();
        assert_eq!(next.segments[0].segment.text, words);
        assert_eq!(window.preview(&face, &show).unwrap(), None);
        assert_eq!(
            window.dispatch(&face, &show),
            Err(SpokenFaceRefusal::SpeechPressure)
        );
        assert_eq!(
            window.acknowledge(SpokenBatchDelivery::Completed(receipt(&next))),
            Err(SpokenFaceRefusal::SpeechReceipt)
        );
        let done = window
            .acknowledge(SpokenBatchDelivery::Completed(receipt(&packet)))
            .unwrap()
            .unwrap();
        assert_eq!(done.chat_reply, packet.segments[0].chat_reply);
        packet = window.dispatch(&face, &show).unwrap().unwrap();
        assert_eq!(packet, next);
    }
    assert_eq!(window.preview(&face, &show).unwrap(), None);
    window
        .acknowledge(SpokenBatchDelivery::Completed(receipt(&packet)))
        .unwrap()
        .unwrap();
    assert_eq!(window.dispatch(&face, &show).unwrap(), None);
}

#[test]
fn later_publication_during_playback_pins_the_new_revision_without_replaying_history() {
    let mut chat = chat();
    append(&mut chat, 0, "First.");
    let old = chat.face().unwrap();
    let prior = common::available_mask_show(&old);
    let mut window =
        SpokenReplyWindow::new(old.clone(), prior.clone(), "turn/current", 64).unwrap();
    let packet = window.dispatch(&old, &prior).unwrap().unwrap();
    assert_eq!(window.preview(&old, &prior).unwrap(), None);
    append(&mut chat, 1, "Second.");
    let face = chat.face().unwrap();
    let show = common::available_mask_show(&face);
    let next = window.preview(&face, &show).unwrap().unwrap();
    assert_eq!(next.segments[0].segment.text, "Second.");
    window
        .acknowledge(SpokenBatchDelivery::Completed(receipt(&packet)))
        .unwrap()
        .unwrap();
    assert_eq!(
        window.dispatch(&old, &prior),
        Err(SpokenFaceRefusal::StaleFace)
    );
    assert_eq!(window.dispatch(&face, &show).unwrap(), Some(next));
}

#[test]
fn failure_and_cancellation_discard_preview_and_never_advance() {
    let mut chat = chat();
    append(&mut chat, 0, "First.");
    append(&mut chat, 1, "Second.");
    let face = chat.face().unwrap();
    let show = common::available_mask_show(&face);
    for failed in [true, false] {
        let mut window =
            SpokenReplyWindow::new(face.clone(), show.clone(), "turn/current", 64).unwrap();
        let packet = window.dispatch(&face, &show).unwrap().unwrap();
        let next = window.preview(&face, &show).unwrap().unwrap();
        let delivery = if failed {
            SpokenBatchDelivery::Failed("lost".into())
        } else {
            let stop = window.stop(&face, &show, 1).unwrap();
            assert_eq!(
                stop.cancel_stream_identity.as_ref(),
                Some(&packet.stream_identity)
            );
            SpokenBatchDelivery::Completed(receipt(&packet))
        };
        let done = window.acknowledge(delivery).unwrap().unwrap();
        assert_eq!(
            done.outcome,
            if failed {
                SpokenTurnOutcome::Failed("lost".into())
            } else {
                SpokenTurnOutcome::Cancelled
            }
        );
        assert_eq!(window.dispatch(&face, &show).unwrap(), None);
        assert_eq!(
            window.poll_dispatch(&face, &show),
            Ok(SpokenReplyDispatch::Stopped)
        );
        assert_eq!(
            window.acknowledge(SpokenBatchDelivery::Completed(receipt(&next))),
            Err(SpokenFaceRefusal::SpeechReceipt)
        );
    }
}

#[test]
fn bounded_tongues_flow_preserves_every_utf8_byte_of_the_preview() {
    let mut chat = chat();
    append(&mut chat, 0, "First.");
    let wording = "Three, deux, drei. Café au lait.";
    append(&mut chat, 1, wording);
    let face = chat.face().unwrap();
    let show = common::available_mask_show(&face);
    let mut window = SpokenReplyWindow::new(face.clone(), show.clone(), "turn/current", 8).unwrap();
    let first = window.dispatch(&face, &show).unwrap().unwrap();
    let next = window.preview(&face, &show).unwrap().unwrap();
    next.validate(&face, &show).unwrap();
    assert!(next.segments.len() > 1);
    assert_eq!(
        next.segments
            .iter()
            .map(|p| p.segment.text.as_str())
            .collect::<String>(),
        wording
    );
    for packet in &next.segments {
        packet.encode_tongues().unwrap();
    }
    window
        .acknowledge(SpokenBatchDelivery::Completed(receipt(&first)))
        .unwrap()
        .unwrap();
    assert_eq!(window.dispatch(&face, &show).unwrap(), Some(next));
}

#[test]
fn split_row_survives_new_publication_and_previews_its_own_tail_first() {
    let mut chat = chat();
    let wording = "Café. ".repeat(34);
    append(&mut chat, 0, &wording);
    let old = chat.face().unwrap();
    let prior = common::available_mask_show(&old);
    let mut window = SpokenReplyWindow::new(old.clone(), prior.clone(), "turn/current", 4).unwrap();
    let first = window.dispatch(&old, &prior).unwrap().unwrap();
    assert_eq!(
        first.segments.len(),
        conduit_tongues::MAXIMUM_COMMITTED_SEGMENTS
    );
    append(&mut chat, 1, "Next.");
    let face = chat.face().unwrap();
    let show = common::available_mask_show(&face);
    let mut packet = first;
    let mut heard = String::new();
    let mut count = 0;
    loop {
        for item in &packet.segments {
            assert_eq!(item.chat_reply.unwrap().index, 0);
            item.encode_tongues().unwrap();
            heard.push_str(&item.segment.text);
            count += 1;
        }
        let preview = window.preview(&face, &show).unwrap().unwrap();
        assert_eq!(window.preview(&face, &show).unwrap(), None);
        let done = window
            .acknowledge(SpokenBatchDelivery::Completed(receipt(&packet)))
            .unwrap();
        assert_eq!(
            window.dispatch(&old, &prior),
            Err(SpokenFaceRefusal::StaleFace)
        );
        packet = window.dispatch(&face, &show).unwrap().unwrap();
        assert_eq!(packet, preview);
        packet.validate(&face, &show).unwrap();
        if let Some(done) = done {
            assert_eq!(done.completed_segments, count);
            assert_eq!(done.outcome, SpokenTurnOutcome::Completed);
            break;
        }
    }
    assert_eq!(heard, wording);
    assert_eq!(packet.segments[0].chat_reply.unwrap().index, 1);
    assert_eq!(
        packet
            .segments
            .iter()
            .map(|s| s.segment.text.as_str())
            .collect::<String>(),
        "Next."
    );
}

#[test]
fn changed_split_row_cannot_inherit_the_acknowledged_prefix() {
    let mut original = chat();
    append(&mut original, 0, &"a".repeat(160));
    let face = original.face().unwrap();
    let show = common::available_mask_show(&face);
    let mut window = SpokenReplyWindow::new(face.clone(), show.clone(), "turn/current", 4).unwrap();
    let first = window.dispatch(&face, &show).unwrap().unwrap();

    let mut changed = chat();
    append(&mut changed, 0, &"b".repeat(160));
    append(&mut changed, 1, "Next.");
    let newer = changed.face().unwrap();
    let replacement = common::available_mask_show(&newer);
    assert_eq!(
        window.preview(&newer, &replacement),
        Err(SpokenFaceRefusal::ChatReplyOutOfOrder)
    );
    let tail = window.preview(&face, &show).unwrap().unwrap();
    assert_eq!(
        window
            .acknowledge(SpokenBatchDelivery::Completed(receipt(&first)))
            .unwrap(),
        None
    );
    assert_eq!(
        window.dispatch(&newer, &replacement),
        Err(SpokenFaceRefusal::ChatReplyOutOfOrder)
    );
    assert_eq!(window.dispatch(&face, &show).unwrap(), Some(tail.clone()));
    let done = window
        .acknowledge(SpokenBatchDelivery::Completed(receipt(&tail)))
        .unwrap()
        .unwrap();
    assert_eq!(done.completed_segments, 40);
    assert_eq!(done.produced_pcm_bytes, 512);
}

#[test]
fn waiting_between_publications_is_not_final_drain() {
    use SpokenReplyDispatch::*;
    let mut state = chat();
    let initial = state.face().unwrap();
    let show = common::available_mask_show(&initial);
    let mut window =
        SpokenReplyWindow::new(initial.clone(), show.clone(), "turn/current", 64).unwrap();
    assert_eq!(window.poll_dispatch(&initial, &show), Ok(Waiting));
    append(&mut state, 0, "First.");
    let first = state.face().unwrap();
    let first_show = common::available_mask_show(&first);
    let Batch(first_packet) = window.poll_dispatch(&first, &first_show).unwrap() else {
        panic!()
    };
    window
        .acknowledge(SpokenBatchDelivery::Completed(receipt(&first_packet)))
        .unwrap();
    assert_eq!(window.poll_dispatch(&first, &first_show), Ok(Waiting));
    append(&mut state, 1, "Second.");
    state.finish_body_reply_stream().unwrap();
    let last = state.face().unwrap();
    let last_show = common::available_mask_show(&last);
    let Batch(last_packet) = window.poll_dispatch(&last, &last_show).unwrap() else {
        panic!()
    };
    assert_eq!(last_packet.segments[0].segment.text, "Second.");
    assert_eq!(
        window.poll_dispatch(&last, &last_show),
        Err(SpokenFaceRefusal::SpeechPressure)
    );
    assert_eq!(
        window.acknowledge(SpokenBatchDelivery::Completed(receipt(&first_packet))),
        Err(SpokenFaceRefusal::SpeechReceipt)
    );
    assert_eq!(
        window.poll_dispatch(&last, &last_show),
        Err(SpokenFaceRefusal::SpeechPressure)
    );
    window
        .acknowledge(SpokenBatchDelivery::Completed(receipt(&last_packet)))
        .unwrap();
    assert_eq!(window.poll_dispatch(&last, &last_show), Ok(SourceClosed));
    assert!(window.poll_dispatch(&first, &first_show).is_err());
}
