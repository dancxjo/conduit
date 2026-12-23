//! Real Todo projection under a fixture Host subject. The kernel and CPU
//! display establish Mask delivery, not an installed Todo owner mutation.
use super::CountingDisplay;
use crate::native_face_mask::*;
use alloc::{format, vec};
use conduit_conduitos_mask_offer::NativeMaskStorageProfile;
use conduit_face::{FaceSubject, ManifestationLifecycle, TODO_LAYOUT_MASK_SOURCE};
#[path = "../../../../plots/todo/face/tests/common/face.rs"]
mod todo;

fn local_face(mask: &NativeFaceMask, count: usize, revision: u64) -> Face {
    let mut face = todo::face(count, count, true);
    // This local Host publishes a test projection. No Todo Body Play is issued.
    face.revision = revision;
    let plan = mask.producer.plan();
    face.basis.source_document_id = Some(plan.source_document_id.clone());
    face.basis.checked_plot_id = Some(plan.checked_plot_id.clone());
    face.basis.expanded_plot_id = Some(plan.expanded_plot_id.clone());
    face.basis.plan_id = Some(plan.plan_id.clone());
    face.basis.active_play_id = None;
    face.subjects.push(FaceSubject {
        identity: "fixture/host".into(),
        role: FaceRole::Host,
        name: "Test display".into(),
    });
    todo::rehash(face)
}

fn prepare(root: &str) -> Result<NativeFaceMask, NativeFaceMaskError> {
    let provider = crate::product_bases::fixture_surface_provider();
    NativeFaceMask::prepare_layout_document(
        "host/todo".into(),
        "boot/todo".into(),
        OfferGeneration(1),
        "build",
        "surface/todo",
        &provider,
        TODO_LAYOUT_MASK_SOURCE,
        root,
        NativeMaskStorageProfile::Collection,
    )
}

#[test]
fn checked_todo_document_delivers_bounded_items_and_rejects_stale_returns() {
    let mut mask = prepare("todo-mask-flat-compact").unwrap();
    let mut display = CountingDisplay::default();
    let mut previous = None;
    for (sequence, count) in [(1, 0), (2, 3), (3, conduit_todo_plot::MAX_TODO_ITEMS)] {
        let face = local_face(&mask, count, sequence);
        mask.present(face.clone(), sequence, sequence, &mut display)
            .unwrap();
        assert_eq!(mask.component_fallback(), None);
        let show = mask.show().unwrap().clone();
        assert_eq!(show.show.lifecycle, ManifestationLifecycle::Available);
        let receipt = mask.render_receipt().unwrap();
        assert_eq!(receipt.mask_plan_id, show.show.plan_id);
        assert_eq!(receipt.active_play_id, show.show.active_play_id);
        assert!(receipt.scanout_pixels_written > 0);
        assert_eq!(mask.scene().unwrap().face(), &face);
        assert_eq!(show.face_revision, face.revision);
        assert_eq!(show.face_id, face.identity);
        let recipe = mask.component_configuration().unwrap();
        let prepared = conduit_face::prepare_component_recipe(
            conduit_core::StructuredInfoValue::from_canonical_bytes(
                recipe.recipe.canonical_value(),
            )
            .unwrap(),
            &face,
        )
        .unwrap();
        let mut items = 0;
        for (subject, region) in face.subjects.iter().zip(prepared.subject_regions) {
            if subject.role != FaceRole::Item {
                continue;
            }
            items += 1;
            assert_eq!(region, Some(1));
            assert_eq!(subject.identity, format!("todo/item/task-{items}"));
            let action = format!("todo.complete.task-{items}");
            let interaction = FaceInteraction::new(
                &face,
                &show,
                &action,
                &subject.identity,
                vec![],
                items as u64,
            )
            .unwrap();
            interaction.validate_against(&face, &show).unwrap();
        }
        assert_eq!(items, count);
        if let Some(stale) = previous.take() {
            assert!(matches!(
                mask.submit(stale),
                Err(NativeFaceMaskError::Mask(NativeMaskPlayError::Interaction(
                    conduit_face::FaceInteractionRefusal::StaleFace
                )))
            ));
            assert_eq!(mask.show(), Some(&show));
        }
        if count > 0 {
            let interaction = FaceInteraction::new(
                &face,
                &show,
                &format!("todo.complete.task-{count}"),
                &format!("todo/item/task-{count}"),
                vec![],
                count as u64,
            )
            .unwrap();
            let mut crossed = interaction.clone();
            crossed.target = "todo/item/task-1".into();
            let mut forged = interaction.clone();
            forged
                .arguments
                .push(conduit_face::FaceInteractionArgument {
                    name: "unexpected".into(),
                    value_kind: "Text".into(),
                    value: vec![1],
                });
            for (bad, expected) in [
                (crossed, conduit_face::FaceInteractionRefusal::WrongTarget),
                (
                    forged,
                    conduit_face::FaceInteractionRefusal::UnknownArgument,
                ),
            ] {
                assert_eq!(
                    mask.submit(bad),
                    Err(NativeFaceMaskError::Mask(NativeMaskPlayError::Interaction(
                        expected
                    )))
                );
                assert_eq!(mask.show(), Some(&show));
            }
            let returned = mask.submit(interaction.clone()).unwrap();
            assert_eq!(returned.interaction, interaction);
            assert_eq!(returned.show_id, show.show_id);
            assert_eq!(
                mask.submit(interaction.clone()),
                Err(NativeFaceMaskError::Face)
            );
            previous = Some(interaction);
        }
    }
}

#[test]
fn unknown_root_or_failed_display_cannot_publish_a_todo_show() {
    assert!(matches!(
        prepare("todo-mask-unknown"),
        Err(NativeFaceMaskError::Plan)
    ));
    let mut mask = prepare("todo-mask-flat-compact").unwrap();
    let mut display = CountingDisplay {
        fail: true,
        ..Default::default()
    };
    let face = local_face(&mask, 3, 1);
    assert!(matches!(
        mask.present(face, 1, 1, &mut display),
        Err(NativeFaceMaskError::Compositor(
            crate::native_compositor::NativeCompositorError::Display(
                crate::display::DisplayError::Lost
            )
        ))
    ));
    assert!(mask.show().is_none());
    assert!(mask.render_receipt().is_none());
}

#[test]
fn suspended_layout_retires_the_exact_pending_return() {
    let mut mask = prepare("todo-mask-flat-spacious").unwrap();
    let face = local_face(&mask, 3, 1);
    let mut display = CountingDisplay::default();
    mask.present(face.clone(), 1, 1, &mut display).unwrap();
    let held = FaceInteraction::new(
        &face,
        mask.show().unwrap(),
        "todo.complete.task-2",
        "todo/item/task-2",
        vec![],
        1,
    )
    .unwrap();
    mask.suspend().unwrap();
    assert!(mask.show().is_none());
    assert!(mask.render_receipt().is_none());
    assert_eq!(mask.submit(held), Err(NativeFaceMaskError::Face));
}
