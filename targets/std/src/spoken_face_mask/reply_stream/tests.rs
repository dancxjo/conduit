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
fn delayed_drain_allows_one_refresh_to_deliver_both_queued_sentences() {
    let mut chat = chat(4);
    let first = commit(&mut chat, 0, "First sentence.");
    let mut mask =
        SpokenChatReply::new(first.clone(), available_mask_show(&first), STREAM).unwrap();
    let first_packet = mask.next_segment_up_to(1024).unwrap().unwrap();
    assert_eq!(first_packet.segment.text, "First sentence.");

    // The producer continues while the reader still owns the first packet.
    commit(&mut chat, 1, "Second sentence.");
    let latest = commit(&mut chat, 2, "Third sentence.");
    assert_eq!(
        mask.refresh(latest.clone(), available_mask_show(&latest)),
        Err(SpokenFaceRefusal::SpeechPressure.into())
    );
    assert_eq!(mask.source().0, &first);
    mask.acknowledge(SpokenDelivery::Completed(receipt(&first_packet)))
        .unwrap()
        .unwrap();
    mask.refresh(latest.clone(), available_mask_show(&latest))
        .unwrap();

    for expected in ["Second sentence.", "Third sentence."] {
        let packet = mask.next_segment_up_to(1024).unwrap().unwrap();
        assert_eq!(packet.segment.text, expected);
        assert_eq!(packet.face_revision, latest.revision);
        mask.acknowledge(SpokenDelivery::Completed(receipt(&packet)))
            .unwrap()
            .unwrap();
    }
    assert!(mask.next_segment_up_to(1024).unwrap().is_none());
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
fn reply_refresh_keeps_the_exact_face_producer_and_accepts_new_signs() {
    let mut chat = chat(4);
    let initial = commit(&mut chat, 0, "First.");
    let next = commit(&mut chat, 1, "Second.");
    let mut basis = initial.basis.clone();
    basis.source_document_id = Some("source/chat".into());
    basis.checked_plot_id = Some("checked/chat".into());
    basis.expanded_plot_id = Some("expanded/chat".into());
    let initial = with_basis(initial, basis.clone());
    let mut mask =
        SpokenChatReply::new(initial.clone(), available_mask_show(&initial), STREAM).unwrap();

    let mut different_source = basis.clone();
    different_source.source_document_id = Some("source/other".into());
    let mut different_checked = basis.clone();
    different_checked.checked_plot_id = Some("checked/other".into());
    let mut different_expanded = basis.clone();
    different_expanded.expanded_plot_id = Some("expanded/other".into());
    for other in [different_source, different_checked, different_expanded] {
        let face = with_basis(next.clone(), other);
        assert!(face.validate().is_ok());
        assert_eq!(
            mask.refresh(face.clone(), available_mask_show(&face)),
            Err(SpokenChatReplyRefusal::DifferentSource)
        );
        assert_eq!(mask.source().0, &initial);
    }

    basis.sign_ids.push("sign/chat/next".into());
    let next = with_basis(next, basis);
    mask.refresh(next.clone(), available_mask_show(&next))
        .unwrap();
    assert_eq!(mask.source().0, &next);
}

fn with_basis(face: Face, basis: conduit_face::FaceBasis) -> Face {
    Face::new_with_semantics(
        face.revision,
        basis,
        face.subjects,
        face.relationships,
        face.properties,
        face.text,
        face.actions,
        face.disclosures,
    )
    .unwrap()
}
