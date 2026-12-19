//! The same planned speaker used by Face readings drains newly committed reply rows.
use super::*;
use conduit_chat::{ChatFaceConfiguration, ChatFaceState};
use conduit_tongues::{encode_speakable_segment, StreamingSpeechCommitter};

use crate::spoken_face_mask::SpokenChatReply;

#[test]
fn selected_speaker_drains_a_reply_prefix_before_the_later_text_exists() {
    const STREAM: &str = "fixture/committed-reply";
    let mut chat = ChatFaceState::new(ChatFaceConfiguration {
        title: "Chat".into(),
        history_label: "Conversation".into(),
        input_label: "Message".into(),
        submit_label: "Send".into(),
        status_label: "Connection".into(),
        maximum_message_bytes: 256,
        maximum_history_items: 4,
    })
    .unwrap();

    let face = chat.face().unwrap();
    let mut mask =
        SpokenChatReply::new(face.clone(), common::available_mask_show(&face), STREAM).unwrap();
    let (config, selection, authorization) = selected_fake_playback(FakePlaybackBehavior::Success);
    let mut host = StdHost::new_with_playback(
        config.clone(),
        StdHostComposition::minimal().with_text(),
        selection.clone(),
    )
    .unwrap();
    let boot = host.advertisement().clone();
    let language = crate::hosted_language::tests::request("language/english");
    let control = crate::RunControl::default();
    let mut producer = StreamingSpeechCommitter::new(STREAM).unwrap();

    // The remainder is withheld until the selected speaker acknowledges this Play.
    let prefix = producer.push("First sentence. Here is the").unwrap();
    let [first] = prefix.as_slice() else {
        panic!("the first sentence must commit while generation continues");
    };
    let mut deliver = |segment: &conduit_tongues::SpeakableSegment, expected: &str| {
        chat.receive_reply_envelope(&encode_speakable_segment(segment).unwrap())
            .unwrap();
        let face = chat.face().unwrap();
        let show = common::available_mask_show(&face);
        mask.refresh(face, show).unwrap();
        let batch = mask.next_batch().unwrap().unwrap();
        assert_eq!(batch.segments.len(), 1);
        assert_eq!(batch.segments[0].segment.text, expected);
        let (source, show) = mask.source();
        let result = super::super::playback::run_selected_spoken_playback(
            source,
            show,
            &batch,
            &language,
            &"00".repeat(32),
            config.clone(),
            selection.clone(),
            &authorization,
            &control,
            &mut host,
            false,
        )
        .unwrap();
        assert_eq!(result.outcome, SpokenPlaybackOutcome::Completed);
        assert_eq!(result.playback.lifecycle, PlaybackLifecycle::StoppedClosed);
        assert_eq!(result.playback.metrics.underruns, 0);
        assert_eq!(result.source_segments_sha256, batch.source_segments_sha256);
        let receipt = mask.acknowledge_batch(result.delivery()).unwrap().unwrap();
        assert_eq!(receipt.outcome, SpokenTurnOutcome::Completed);
        assert_eq!(receipt.completed_segments, 1);
        assert_eq!(
            receipt.produced_pcm_bytes,
            result.playback.metrics.frames_committed * 4
        );
        assert!(mask.next_batch().unwrap().is_none());
        result.playback_play_id
    };
    let opening = deliver(first, "First sentence. ");
    let mut suffix = producer
        .push(" rest of the second sentence. Finally, the third sentence.")
        .unwrap();
    suffix.extend(producer.close().unwrap());
    let [second, third] = suffix.as_slice() else {
        panic!("the completion must preserve both remaining sentences");
    };
    let continuation = deliver(second, "Here is the rest of the second sentence. ");
    let end = deliver(third, "Finally, the third sentence.");
    assert_ne!(opening, continuation);
    assert_ne!(continuation, end);
    assert_ne!(end, opening);
    assert_eq!(host.advertisement(), &boot);
}
