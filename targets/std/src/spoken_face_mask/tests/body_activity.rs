use super::*;
use conduit_face::{BodyFace, FaceContext, FaceFocus};

#[test]
fn direct_activity_reads_the_acknowledged_body_face() {
    let plot = common::checked_renderer_plot();
    let host = common::host(
        "activity-host",
        "activity-boot",
        "renderer-wayland",
        "face/renderer-wayland@1",
        "patchbay-native/wayland@1",
        "face/base/wayland-surface@1",
        common::WAYLAND_RESOURCE,
    );
    let plan = common::plan_for(&plot, host.clone());
    let body = conduit_body::Body::born(
        plot.source_document_id.clone(),
        plot.checked_plot_id.clone(),
        1,
        "sign/born".into(),
    )
    .unwrap();
    let (awake, wake) = body.wake(1, "sign/wake".into()).unwrap();
    let planned = wake.plan_ready(&plan, "sign/plan".into()).unwrap();
    let running = planned
        .play_started(
            &conduit_core::bind_active_play(&plan.plan_id, &host.host_id, &host.boot_id, 1),
            "sign/play".into(),
        )
        .unwrap();
    let message = conduit_tongues::committed_user_message(
        &conduit_tongues::RecognitionEvent::CommittedSegment {
            role: conduit_tongues::TextRole::Recognition,
            segment_id: conduit_tongues::SegmentId("current-activity".into()),
            text: "Pete, what are you doing right now?".into(),
            words: Vec::new(),
            language: None,
            speaker_id: None,
            confidence: None,
        },
    )
    .unwrap()
    .unwrap();
    let encoded = conduit_tongues::encode_committed_user_message(&message).unwrap();
    let addresses = conduit_text::AddressSet::new(&["Pete"]).unwrap();
    for (body, wake, expected) in [
        (&body, None, "I'm resting."),
        (&awake, Some(&planned), "I'm awake, with no active play."),
        (&awake, Some(&running), "I'm running my current plots."),
    ] {
        let face = BodyFace::project(
            body,
            wake,
            1,
            FaceContext::Overview,
            FaceFocus::Body,
            vec![],
        )
        .unwrap()
        .face;
        let show = available_mask_show(&face);
        let mut reader = SpokenFaceSession::new(face.clone(), show.clone()).unwrap();
        assert!(matches!(
            reader.route_committed_turn(&face, &show, &encoded, Some(&addresses), 1),
            Ok(CommittedSpokenTurn::Reading(reading)) if reading.reading
        ));
        let packet = reader.next_segment().unwrap().unwrap();
        let Some(FaceUtteranceProvenance::Property(property)) = packet.clause_provenance else {
            panic!("body activity lost the exact lifecycle property");
        };
        let property = &face.properties[*property.index() as usize];
        assert_eq!(property.name, "lifecycle-state");
        assert_eq!(packet.segment.text, expected);
    }
    assert_eq!(
        ReaderCommand::requested_reading("What game are you currently playing?"),
        None
    );
}
