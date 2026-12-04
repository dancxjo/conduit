//! Immutable neighbor frames and finite, exact-Show presentation phases.
use super::super::tests::{face, fixture};
use super::*;
use conduit_human::{KeyEvent, KeyModifiers, KeyTransition};

fn reader() -> (NativeFaceScene, MaskShow) {
    let face = face(7);
    let show = fixture::show(&face);
    let mut scene = NativeFaceScene::prepare(face, 320, 240).unwrap();
    scene.show_details(true);
    assert!(scene.pages() > 1);
    (scene, show)
}

fn release(scene: &mut NativeFaceScene, show: &MaskShow, start: i16, end: i16) {
    scene
        .pointer_sample(start, 100, true, true, show, 1)
        .unwrap();
    scene
        .pointer_sample(end, 100, true, false, show, 2)
        .unwrap();
    assert!(matches!(
        scene
            .pointer_sample(end, 100, false, false, show, 3)
            .unwrap(),
        FaceSceneInput::Changed
    ));
}

#[test]
fn alternate_frames_are_immutable_and_match_unfocused_page_navigation() {
    let (mut scene, show) = reader();
    let controls = scene.page_controls().unwrap().unwrap();
    scene
        .pointer_sample(
            controls.next.x + 5,
            controls.next.y + 5,
            true,
            true,
            &show,
            1,
        )
        .unwrap();
    let current = scene.frame().unwrap().scene;
    let focus = scene.focused();
    let presentation = scene.reading_presentation();
    let alternate = scene.frame_at_page(1).unwrap();
    assert_eq!(alternate.page, 1);
    assert!(alternate.hits.is_empty());
    let (mut navigated, _) = reader();
    navigated.turn_page(true);
    assert_eq!(alternate.scene, navigated.frame().unwrap().scene);
    assert_eq!(scene.page(), 0);
    assert_eq!(scene.focused(), focus);
    assert_eq!(scene.frame().unwrap().scene, current);
    assert_eq!(scene.reading_presentation(), presentation);
    assert!(matches!(
        scene.frame_at_page(scene.pages()),
        Err(FaceSceneError::InvalidExtent)
    ));
}

#[test]
fn photographic_neighbor_uses_the_requested_page_without_changing_selection() {
    let face = super::super::ambient_component_tests::picture_fixture();
    let expression = conduit_face::picture_frame_expression().unwrap();
    let mut scene =
        NativeFaceScene::prepare_picture_frame(face, 640, 480, true, &expression, None).unwrap();
    let cover = scene.frame().unwrap().scene;
    assert!(cover.commands()[0].image_key().is_some());
    let neighbor = scene.frame_at_page(1).unwrap().scene;
    assert!(
        neighbor
            .commands()
            .iter()
            .all(|command| command.image_key().is_none())
    );
    assert_eq!(scene.page(), 0);
    scene.turn_page(true);
    assert_eq!(scene.frame().unwrap().scene, neighbor);
    assert_eq!(scene.frame_at_page(0).unwrap().scene, cover);
    assert_eq!(scene.page(), 1);
}

#[test]
fn release_defaults_to_immediate_and_pumped_commit_has_exactly_eight_phases() {
    let (mut scene, show) = reader();
    release(&mut scene, &show, 220, 120);
    assert_eq!(scene.page(), 1);
    assert!(!scene.reading_settle_pending());
    assert_eq!(scene.reading_presentation().base_x, 0);
    scene.turn_page(false);
    scene.set_reading_settle_enabled(true);
    release(&mut scene, &show, 220, 120);
    assert_eq!(scene.page(), 1, "logical page changes only on release");
    let initial = scene.reading_presentation();
    assert_eq!(
        initial,
        ReadingPresentation {
            base_page: 0,
            base_x: -100,
            adjacent: Some(ReadingPage { page: 1, x: 220 })
        }
    );
    let mut previous = initial.base_x;
    for phase in 1..=8 {
        assert!(scene.advance_reading_settle(&show).unwrap());
        assert_eq!(scene.page(), 1);
        let presentation = scene.reading_presentation();
        if phase < 8 {
            assert!(presentation.base_x < previous);
            assert_eq!(presentation.adjacent.unwrap().x - presentation.base_x, 320);
            previous = presentation.base_x;
        } else {
            assert_eq!(
                presentation,
                ReadingPresentation {
                    base_page: 1,
                    base_x: 0,
                    adjacent: None
                }
            );
        }
    }
    assert!(!scene.reading_settle_pending());
    assert!(!scene.advance_reading_settle(&show).unwrap());
    // The reverse release retains the prior page at a positive signed offset.
    release(&mut scene, &show, 100, 200);
    assert_eq!(scene.page(), 0);
    assert_eq!(
        scene.reading_presentation(),
        ReadingPresentation {
            base_page: 1,
            base_x: 100,
            adjacent: Some(ReadingPage { page: 0, x: -220 })
        }
    );
}

#[test]
fn short_drag_and_unavailable_endpoint_settle_back_without_turning() {
    for (start, end, expected) in [(220, 190, -30), (100, 200, 25)] {
        let (mut scene, show) = reader();
        scene.set_reading_settle_enabled(true);
        release(&mut scene, &show, start, end);
        assert_eq!(scene.page(), 0);
        assert_eq!(scene.reading_presentation().base_x, expected);
        for _ in 0..8 {
            assert!(scene.advance_reading_settle(&show).unwrap());
        }
        assert!(!scene.reading_settle_pending());
        assert_eq!(scene.page(), 0);
        assert_eq!(scene.reading_presentation().base_x, 0);
    }
}

#[test]
fn competing_input_view_notice_and_replacement_show_cancel_settling() {
    for cancel in 0..8 {
        let (mut scene, show) = reader();
        scene.set_reading_settle_enabled(true);
        release(&mut scene, &show, 220, 120);
        assert!(scene.reading_settle_pending());
        match cancel {
            0 => {
                assert!(scene.cancel_pointer_gesture());
            }
            1 => scene.show_details(false),
            2 => {
                scene
                    .key(
                        KeyEvent::new(43, KeyTransition::Pressed, KeyModifiers::NONE).unwrap(),
                        &show,
                        4,
                    )
                    .unwrap();
            }
            3 => {
                scene.set_local_notice("Refresh").unwrap();
            }
            4 => {
                assert!(matches!(
                    scene
                        .pointer_sample(100, 100, true, true, &show, 4)
                        .unwrap(),
                    FaceSceneInput::Changed
                ));
                assert!(matches!(
                    scene
                        .pointer_sample(100, 100, false, false, &show, 5)
                        .unwrap(),
                    FaceSceneInput::Unchanged
                ));
            }
            5 => {
                let terminal = show.planned_mask.show_placement();
                let active = conduit_core::bind_active_play(
                    &show.planned_mask.plan.plan_id,
                    &terminal.host_id,
                    &terminal.boot_id,
                    2,
                );
                let replacement = MaskShow::prepared(
                    &show.planned_mask,
                    scene.face(),
                    active,
                    scene.face.subjects[0].identity.clone(),
                    "fixture/native-face-scene".into(),
                    "replacement/prepared".into(),
                )
                .unwrap()
                .transition(
                    conduit_face::ManifestationLifecycle::Available,
                    "replacement/acknowledged".into(),
                )
                .unwrap();
                assert_ne!(replacement.show_id, show.show_id);
                replacement.validate(scene.face()).unwrap();
                assert_eq!(
                    scene.advance_reading_settle(&replacement),
                    Err(FaceSceneError::StaleFace)
                );
            }
            6 => scene.set_reading_settle_enabled(false),
            _ => {
                assert!(matches!(
                    scene.pointer(100, 100, &show, 4).unwrap(),
                    FaceSceneInput::Changed
                ));
            }
        }
        assert!(!scene.reading_settle_pending());
        assert_eq!(scene.reading_presentation().base_x, 0);
    }
}

#[test]
fn completed_pointer_cancels_displacement_before_footer_navigation() {
    let (mut scene, show) = reader();
    let next = scene.page_controls().unwrap().unwrap().next;
    scene
        .pointer_sample(200, 100, true, true, &show, 1)
        .unwrap();
    scene
        .pointer_sample(100, 100, true, false, &show, 2)
        .unwrap();
    assert_ne!(scene.page_drag_offset(), 0);
    assert!(matches!(
        scene.pointer(next.x + 5, next.y + 5, &show, 3).unwrap(),
        FaceSceneInput::Changed
    ));
    assert_eq!(scene.page(), 0);
    assert_eq!(scene.page_drag_offset(), 0);
}
