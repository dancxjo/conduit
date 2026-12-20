use super::*;
use crate::spoken_face_mask::{available_mask_show, tests::receipt};
use conduit_chat::{ChatFaceConfiguration, ChatFaceState, CommittedChatReplySegment};

const STREAM: &str = "pete/reply/1";

fn chat(history: usize) -> ChatFaceState {
    ChatFaceState::new(ChatFaceConfiguration {
        title: "Pete".into(),
        history_label: "Conversation".into(),
        input_label: "Message".into(),
        submit_label: "Send".into(),
        status_label: "Connection".into(),
        maximum_message_bytes: 256,
        maximum_history_items: history,
    })
    .unwrap()
}

fn commit(chat: &mut ChatFaceState, sequence: u32, text: &str) -> Face {
    chat.receive_reply_segment(CommittedChatReplySegment {
        stream: STREAM,
        sequence,
        text,
    })
    .unwrap();
    chat.face().unwrap()
}

#[test]
fn reply_uses_exact_next_row_across_face_refresh_and_audio_credit() {
    let mut chat = chat(4);
    let first = commit(&mut chat, 0, "First sentence.");
    let mut mask =
        SpokenChatReply::new(first.clone(), available_mask_show(&first), STREAM).unwrap();
    let packet = mask.next_segment_up_to(6).unwrap().unwrap();
    assert_eq!(packet.segment.text, "First ");
    let second = commit(&mut chat, 1, "Second sentence.");
    assert_eq!(
        mask.refresh(second.clone(), available_mask_show(&second)),
        Err(SpokenFaceRefusal::SpeechPressure.into()),
    );
    let mut wrong_receipt = receipt(&packet);
    wrong_receipt.source_show_id.push_str("/different");
    assert!(matches!(
        mask.acknowledge(SpokenDelivery::Completed(wrong_receipt)),
        Err(SpokenChatReplyRefusal::Reader(
            SpokenFaceRefusal::SpeechReceipt
        ))
    ));
    assert!(mask
        .acknowledge(SpokenDelivery::Completed(receipt(&packet)))
        .unwrap()
        .is_none());
    let rest = mask.next_segment_up_to(1024).unwrap().unwrap();
    assert_eq!(rest.segment.text, "sentence.");
    assert_eq!(
        mask.acknowledge(SpokenDelivery::Completed(receipt(&rest)))
            .unwrap()
            .unwrap()
            .outcome,
        SpokenTurnOutcome::Completed,
    );
    assert!(mask.next_segment_up_to(1024).unwrap().is_none());

    mask.refresh(second.clone(), available_mask_show(&second))
        .unwrap();
    assert_eq!(
        mask.refresh(first.clone(), available_mask_show(&first)),
        Err(SpokenFaceRefusal::StaleFace.into()),
    );
    let packet = mask.next_segment_up_to(1024).unwrap().unwrap();
    assert_eq!(packet.segment.text, "Second sentence.");
    assert_eq!(packet.face_revision, second.revision);
    mask.acknowledge(SpokenDelivery::Completed(receipt(&packet)))
        .unwrap()
        .unwrap();

    let third = commit(&mut chat, 2, "Third sentence.");
    mask.refresh(third.clone(), available_mask_show(&third))
        .unwrap();
    let packet = mask.next_segment_up_to(1024).unwrap().unwrap();
    assert_eq!(packet.segment.text, "Third sentence.");
    assert_eq!(
        mask.cancel().unwrap().cancel_stream_identity.as_deref(),
        Some(packet.segment.stream_identity.as_str()),
    );
    assert_eq!(
        mask.acknowledge(SpokenDelivery::Cancelled)
            .unwrap()
            .unwrap()
            .outcome,
        SpokenTurnOutcome::Cancelled,
    );
    assert!(matches!(
        mask.next_segment_up_to(1024),
        Err(SpokenChatReplyRefusal::Terminal)
    ));
}

#[test]
fn reply_refuses_to_skip_a_committed_row_that_fell_out_of_history() {
    let mut chat = chat(1);
    let first = commit(&mut chat, 0, "First.");
    let mut mask =
        SpokenChatReply::new(first.clone(), available_mask_show(&first), STREAM).unwrap();
    let second = commit(&mut chat, 1, "Second.");
    mask.refresh(second.clone(), available_mask_show(&second))
        .unwrap();
    assert!(matches!(
        mask.next_segment_up_to(1024),
        Err(SpokenChatReplyRefusal::SegmentGap)
    ));
}

#[test]
fn a_selected_playback_failure_keeps_the_tail_silent() {
    let mut chat = chat(4);
    commit(&mut chat, 0, "First.");
    let face = commit(&mut chat, 1, "Second.");
    let mut mask = SpokenChatReply::new(face.clone(), available_mask_show(&face), STREAM).unwrap();
    let batch = mask.next_batch().unwrap().unwrap();
    let (source, show) = mask.source();
    batch.validate(source, show).unwrap();
    assert_eq!(batch.segments[0].segment.text, "First.");
    let receipt = mask
        .acknowledge_batch(SpokenBatchDelivery::Failed("speaker failed".into()))
        .unwrap()
        .unwrap();
    assert_eq!(receipt.completed_segments, 0);
    assert_eq!(
        receipt.outcome,
        SpokenTurnOutcome::Failed("speaker failed".into())
    );
    assert!(matches!(
        mask.next_batch(),
        Err(SpokenChatReplyRefusal::Terminal)
    ));
}

#[test]
fn exact_speaker_receipt_releases_the_reader_for_the_next_face_row() {
    use crate::spoken_face_mask::ObservedReadingPacket;
    use conduit_audio::{ObservedPcmDrain, ReplyPlaybackCompletion};
    use conduit_core::bind_active_play;

    let mut chat = chat(4);
    let first = commit(&mut chat, 0, "The first sentence.");
    let mut mask =
        SpokenChatReply::new(first.clone(), available_mask_show(&first), STREAM).unwrap();
    let packet = mask.next_segment_up_to(1024).unwrap().unwrap();
    let play = bind_active_play(
        &"speaker-plan".into(),
        &"speaker-host".into(),
        &"speaker-boot".into(),
        1,
    );
    let foreign = bind_active_play(&play.plan_id, &play.host_id, &play.boot_id, 2);
    let exact = ObservedReadingPacket::prepare(packet, 7, play.clone(), "ab".repeat(32)).unwrap();
    let encoded = exact.segment_bytes().unwrap();
    let conduit_tongues::CommittedReplySpeech::Segment { reply, segment } =
        conduit_tongues::CommittedReplySpeech::decode(&encoded).unwrap()
    else {
        panic!("expected selected speaker input");
    };
    assert_eq!(reply, 7);
    assert_eq!(segment.sequence, 0);
    assert_eq!(segment.text, "The first sentence.");
    assert_eq!(
        conduit_tongues::CommittedReplySpeech::decode(&exact.completion_bytes().unwrap()).unwrap(),
        conduit_tongues::CommittedReplySpeech::Completed { reply: 7 }
    );
    let observed = ObservedPcmDrain {
        frames: 384_000,
        blocks: 1_500,
        pcm_sha256: [0x12; 32],
    };
    let completed = ReplyPlaybackCompletion::Drained { reply: 7, observed }.encode();
    let wrong_reply = ReplyPlaybackCompletion::Drained { reply: 8, observed }.encode();
    assert_eq!(
        exact.observed_delivery(&foreign, &completed),
        Err(SpokenFaceRefusal::SpeechReceipt)
    );
    assert_eq!(
        exact.observed_delivery(&play, &wrong_reply),
        Err(SpokenFaceRefusal::SpeechReceipt)
    );
    let next = commit(&mut chat, 1, "The next sentence.");
    assert_eq!(
        mask.refresh(next.clone(), available_mask_show(&next)),
        Err(SpokenFaceRefusal::SpeechPressure.into())
    );
    let receipt = mask
        .acknowledge(exact.observed_delivery(&play, &completed).unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(receipt.outcome, SpokenTurnOutcome::Completed);
    assert_eq!(receipt.produced_pcm_bytes, 1_536_000);
    mask.refresh(next.clone(), available_mask_show(&next))
        .unwrap();
    assert_eq!(
        mask.next_segment_up_to(1024).unwrap().unwrap().segment.text,
        "The next sentence."
    );
}

#[test]
fn reply_finishes_only_after_the_face_marker_and_the_last_speaker_receipt() {
    let mut chat = chat(4);
    let first = commit(&mut chat, 0, "First sentence.");
    let mut mask =
        SpokenChatReply::new(first.clone(), available_mask_show(&first), STREAM).unwrap();
    let packet = mask.next_segment_up_to(1024).unwrap().unwrap();
    mask.acknowledge(SpokenDelivery::Completed(receipt(&packet)))
        .unwrap();
    assert!(!mask.is_complete().unwrap());

    commit(&mut chat, 1, "Last sentence.");
    chat.complete_reply(STREAM, 1).unwrap();
    let ended = chat.face().unwrap();
    mask.refresh(ended.clone(), available_mask_show(&ended))
        .unwrap();
    assert!(!mask.is_complete().unwrap());
    let packet = mask.next_segment_up_to(1024).unwrap().unwrap();
    assert!(!mask.is_complete().unwrap());
    mask.acknowledge(SpokenDelivery::Completed(receipt(&packet)))
        .unwrap();
    assert!(mask.is_complete().unwrap());
    assert!(mask.next_segment_up_to(1024).unwrap().is_none());
}

#[test]
fn configured_chat_retains_a_full_reply_while_the_first_packet_drains() {
    use conduit_tongues::StreamingSpeechCommitter;

    let configuration = ChatFaceConfiguration {
        title: "Pete".into(),
        history_label: "Conversation".into(),
        input_label: "Message".into(),
        submit_label: "Send".into(),
        status_label: "Connection".into(),
        maximum_message_bytes: 256,
        maximum_history_items: 48,
    };
    let mut prepared = conduit_chat::PreparedChatFace::new(configuration.clone()).unwrap();
    let mut chat = ChatFaceState::new(configuration).unwrap();
    for _ in 0..16 {
        chat.receive(b"Older chat message.").unwrap();
    }
    let text = "Go now. ".repeat(32);
    assert_eq!(text.len(), 256);
    let mut producer = StreamingSpeechCommitter::new(STREAM).unwrap();
    let opening = producer.push(&text[..11]).unwrap();
    let [first_segment] = opening.as_slice() else {
        panic!("generation must commit the first sentence before advancing");
    };
    let first = commit(&mut chat, first_segment.sequence, &first_segment.text);
    let mut mask =
        SpokenChatReply::new(first.clone(), available_mask_show(&first), STREAM).unwrap();
    let first_packet = mask.next_segment_up_to(1024).unwrap().unwrap();
    assert_eq!(first_packet.segment.text, first_segment.text);

    let mut rest = producer.push(&text[11..]).unwrap();
    rest.extend(producer.close().unwrap());
    assert_eq!(rest.len(), 31);
    for segment in &rest {
        commit(&mut chat, segment.sequence, &segment.text);
    }
    chat.complete_reply(STREAM, 31).unwrap();
    assert_eq!(chat.history_len(), 48);
    let latest = chat.face().unwrap();
    assert_eq!(prepared.project(&chat).unwrap(), &latest);
    assert_eq!(
        mask.refresh(latest.clone(), available_mask_show(&latest)),
        Err(SpokenFaceRefusal::SpeechPressure.into())
    );
    mask.acknowledge(SpokenDelivery::Completed(receipt(&first_packet)))
        .unwrap()
        .unwrap();
    mask.refresh(latest.clone(), available_mask_show(&latest))
        .unwrap();

    for expected in &rest {
        let packet = mask.next_segment_up_to(1024).unwrap().unwrap();
        assert_eq!(packet.segment.text, expected.text);
        assert_eq!(packet.face_revision, latest.revision);
        mask.acknowledge(SpokenDelivery::Completed(receipt(&packet)))
            .unwrap()
            .unwrap();
    }
    assert!(mask.is_complete().unwrap());
    assert!(mask.next_segment_up_to(1024).unwrap().is_none());
}

#[test]
fn next_row_preparation_does_not_spend_current_playback_credit() {
    let mut chat = chat(4);
    let first = commit(&mut chat, 0, "First sentence.");
    let mut mask =
        SpokenChatReply::new(first.clone(), available_mask_show(&first), STREAM).unwrap();
    let prefix = mask.next_segment_up_to(6).unwrap().unwrap();
    let second = commit(&mut chat, 1, "Second sentence.");
    assert!(!mask
        .prepare_next_row(second.clone(), available_mask_show(&second))
        .unwrap());
    mask.acknowledge(SpokenDelivery::Completed(receipt(&prefix)))
        .unwrap();
    let current = mask.next_segment_up_to(1024).unwrap().unwrap();
    assert_eq!(current.segment.text, "sentence.");
    assert!(mask
        .prepare_next_row(second.clone(), available_mask_show(&second))
        .unwrap());
    assert!(!mask
        .prepare_next_row(second.clone(), available_mask_show(&second))
        .unwrap());
    assert_eq!(mask.source().0.revision, first.revision);
    let successor = mask.next_prepared_segment_up_to(1024).unwrap().unwrap();
    assert_eq!(successor.segment.text, "Second sentence.");
    assert_eq!(successor.face_revision, second.revision);
    assert!(mask.next_prepared_segment_up_to(1024).unwrap().is_none());
    assert!(mask
        .acknowledge(SpokenDelivery::Completed(receipt(&successor)))
        .is_err());
    assert_eq!(
        mask.next_segment_up_to(1024),
        Err(SpokenFaceRefusal::SpeechPressure.into())
    );
    let mut foreign = receipt(&current);
    foreign.source_show_id.push_str("/foreign");
    assert!(mask
        .acknowledge(SpokenDelivery::Completed(foreign))
        .is_err());
    assert_eq!(mask.source().0.revision, first.revision);

    let terminal = mask
        .acknowledge(SpokenDelivery::Completed(receipt(&current)))
        .unwrap()
        .unwrap();
    assert_eq!(terminal.outcome, SpokenTurnOutcome::Completed);
    assert_eq!(terminal.completed_segments, 2);
    assert_eq!(mask.source().0.revision, second.revision);
    assert_ne!(
        successor.segment.stream_identity,
        current.segment.stream_identity
    );
    let terminal = mask
        .acknowledge(SpokenDelivery::Completed(receipt(&successor)))
        .unwrap()
        .unwrap();
    assert_eq!(terminal.outcome, SpokenTurnOutcome::Completed);
    assert_eq!(terminal.completed_segments, 1);
}

#[test]
fn unsuccessful_playback_discards_prepared_successor() {
    let mut chat = chat(4);
    let first = commit(&mut chat, 0, "First.");
    let mut mask =
        SpokenChatReply::new(first.clone(), available_mask_show(&first), STREAM).unwrap();
    mask.next_segment_up_to(1024).unwrap().unwrap();
    let second = commit(&mut chat, 1, "Second.");
    assert!(mask
        .prepare_next_row(second.clone(), available_mask_show(&second))
        .unwrap());
    let successor = mask.next_prepared_segment_up_to(1024).unwrap().unwrap();
    mask.acknowledge(SpokenDelivery::Failed("speaker failed".into()))
        .unwrap();
    assert!(mask
        .acknowledge(SpokenDelivery::Completed(receipt(&successor)))
        .is_err());
    assert_eq!(mask.source().0.revision, first.revision);
    assert_eq!(
        mask.next_segment_up_to(1024),
        Err(SpokenChatReplyRefusal::Terminal)
    );
}

#[test]
fn each_reply_row_can_prepare_its_successor_from_one_face_revision() {
    let mut chat = chat(4);
    commit(&mut chat, 0, "First.");
    commit(&mut chat, 1, "Second.");
    let face = commit(&mut chat, 2, "Third.");
    let show = available_mask_show(&face);
    let mut mask = SpokenChatReply::new(face.clone(), show.clone(), STREAM).unwrap();
    let first = mask.next_segment_up_to(1024).unwrap().unwrap();

    assert!(mask.prepare_next_row(face.clone(), show.clone()).unwrap());
    let second = mask.next_prepared_segment_up_to(1024).unwrap().unwrap();
    assert_eq!(second.segment.text, "Second.");
    assert!(!mask.can_prepare_next_row(face.revision));
    mask.acknowledge(SpokenDelivery::Completed(receipt(&first)))
        .unwrap();

    assert!(mask.prepare_next_row(face.clone(), show.clone()).unwrap());
    let third = mask.next_prepared_segment_up_to(1024).unwrap().unwrap();
    assert_eq!(third.segment.text, "Third.");
    assert_eq!(third.face_revision, second.face_revision);
    assert_ne!(
        third.segment.stream_identity,
        second.segment.stream_identity
    );
    mask.acknowledge(SpokenDelivery::Completed(receipt(&second)))
        .unwrap();
    assert!(!mask.prepare_next_row(face.clone(), show.clone()).unwrap());
    assert!(!mask.can_prepare_next_row(face.revision));
    mask.acknowledge(SpokenDelivery::Completed(receipt(&third)))
        .unwrap();
}
