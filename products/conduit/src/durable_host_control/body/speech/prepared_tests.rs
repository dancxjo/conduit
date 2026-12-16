use super::*;
use conduit_face::{BodyFace, FaceContext, FaceFocus};

#[path = "../../../../../../semantics/face/tests/common/mod.rs"]
mod common;

#[test]
fn delayed_spoken_reading_refuses_a_changed_play_face_or_show_before_output() {
    let body = conduit_body::Body::born(
        "source/pete".into(),
        "checked/conversation".into(),
        1,
        "sign/born".into(),
    )
    .unwrap();
    let (body, wake) = body.wake(2, "sign/woke".into()).unwrap();
    let project = |revision| {
        BodyFace::project(
            &body,
            Some(&wake),
            revision,
            FaceContext::Overview,
            FaceFocus::Body,
            vec![],
        )
        .unwrap()
        .face
    };
    let face = project(1);
    let show = common::available_mask_show(&face);
    let changed = project(2);
    let changed_show = common::available_mask_show(&changed);
    let play = tests::fixture_play("source/pete", 2);
    let mut successor = play.clone();
    successor.play_sequence += 1;
    let mut host = StdHost::new_with_config(conduit_std_host::StdHostConfig {
        host_id: "host/pete-playback-test".into(),
        boot_id: "boot/pete-playback-test".into(),
        offer_generation: conduit_core::OfferGeneration(1),
    });
    let control = RunControl::default();

    for (current_play, current_face, current_show) in [
        (&successor, &face, &show),
        (&play, &changed, &show),
        (&play, &face, &changed_show),
    ] {
        let mut reader = selected_reader(&face, &show)
            .map_err(SpeechFailure::detail)
            .unwrap();
        reader
            .command(&face, &show, ReaderCommand::Summary, 1)
            .unwrap();
        let prepared = PreparedSpokenReading {
            play: play.clone(),
            reader,
        };
        assert!(matches!(
            prepared.play(&mut host, None, &control, current_play, current_face, current_show),
            Err(SpeechFailure::Refused(detail)) if detail.contains("current Body encounter")
        ));
    }
}
