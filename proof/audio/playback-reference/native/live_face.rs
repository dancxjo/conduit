//! A fixture clock Face with a current Motherbrain civil-time observation.

#[path = "../../../../semantics/face/tests/common/mod.rs"]
mod common;

use conduit_face::{
    Face, FaceBasis, FaceDisclosure, FaceDisclosureLevel, FaceProperty, FacePropertyValue,
    FaceRole, FaceSubject, FaceText, FaceUtteranceProvenance, MaskShow,
};
use conduit_std_host::{
    ambient_clock::PreparedAmbientClock,
    hosted_microphone::PlaybackEchoTurn,
    spoken_face_mask::{SpokenFaceSession, SpokenRecognitionRoute},
};

pub(super) fn route(
    turn: &PlaybackEchoTurn<'_>,
    now_ms: u64,
    output: Option<&mut super::live_output::FixtureSpeechOutput>,
    session: &mut Option<SpokenFaceSession>,
) -> (bool, bool) {
    let clock = PreparedAmbientClock::prepare("America/Los_Angeles")
        .unwrap()
        .project(now_ms)
        .unwrap();
    let face = clock_face(
        clock.local_time(),
        session.as_ref().map(SpokenFaceSession::face),
    );
    let show: MaskShow = common::available_mask_show(&face);
    let session = if let Some(session) = session.as_mut() {
        session
            .refresh_silently(face.clone(), show.clone())
            .unwrap();
        session
    } else {
        session.insert(SpokenFaceSession::new(face.clone(), show.clone()).unwrap())
    };
    match session
        .route_recognized_turn(&face, &show, turn, None, face.revision)
        .unwrap()
    {
        SpokenRecognitionRoute::PerceptionOnly => {
            assert!(session.next_segment().unwrap().is_none());
            (false, false)
        }
        SpokenRecognitionRoute::Conversation(_) => {
            assert!(session.next_segment().unwrap().is_none());
            (true, false)
        }
        SpokenRecognitionRoute::Reading(_) => {
            let batch = session
                .next_batch()
                .unwrap()
                .expect("selected clock wording");
            let [word] = batch.segments.as_slice() else {
                panic!("the fixture clock must produce exactly one segment");
            };
            let Some(FaceUtteranceProvenance::Property(property)) = &word.clause_provenance else {
                panic!("clock reading must retain its exact property provenance");
            };
            let property = &face.properties[*property.index() as usize];
            assert_eq!(property.name, "local-time");
            assert_eq!(
                property.value,
                FacePropertyValue::Text(clock.local_time().into())
            );
            let hour = clock.local_time()[..2].parse::<u8>().unwrap();
            let minute = &clock.local_time()[3..5];
            let suffix = if hour >= 12 { "PM" } else { "AM" };
            assert_eq!(
                word.segment.text,
                format!("It is {}:{minute} {suffix}.", (hour + 11) % 12 + 1)
            );
            if let Some(output) = output {
                output.play(&face, &show, session, &batch);
            }
            (true, true)
        }
    }
}

fn clock_face(local_time: &str, previous: Option<&Face>) -> Face {
    let (revision, basis) = if let Some(previous) = previous {
        (previous.revision + 1, previous.basis.clone())
    } else {
        let plot = common::checked_renderer_plot();
        let plan = common::plan_for(
            &plot,
            common::host(
                "fixture-clock-host",
                "fixture-clock-boot",
                "renderer-wayland",
                "face/renderer-wayland@1",
                "patchbay-native/wayland@1",
                "face/base/wayland-surface@1",
                common::WAYLAND_RESOURCE,
            ),
        );
        let face = common::face(&plot, &plan);
        (
            face.revision,
            FaceBasis {
                body_id: None,
                wake_id: None,
                ..face.basis
            },
        )
    };
    let subject = "fixture/clock";
    Face::new_with_semantics(
        revision,
        basis,
        vec![FaceSubject {
            identity: subject.into(),
            role: FaceRole::Semantic(conduit_core::kind_id("time/civil-observation")),
            name: "Clock".into(),
        }],
        Vec::new(),
        vec![FaceProperty {
            subject: subject.into(),
            name: "local-time".into(),
            value: FacePropertyValue::Text(local_time.into()),
        }],
        vec![FaceText {
            subject: subject.into(),
            text: "Current time.".into(),
        }],
        Vec::new(),
        vec![FaceDisclosure {
            subject: subject.into(),
            level: FaceDisclosureLevel::Primary,
        }],
    )
    .unwrap()
}
