//! The real Mask owns finite presentation phases, never synthetic input.
use super::drag_tests::Pixels;
use super::tests::fixture;
use super::*;
use alloc::vec;

fn prepare(reduced_motion: bool) -> (NativeFaceMask, Pixels) {
    let (mut mask, draft) = fixture();
    mask.visual_constraints.reduced_motion = reduced_motion;
    mask.set_reading_settle_enabled(true).unwrap();
    let face = draft.face(&mask.birth_basis("arrival/stitched")).unwrap();
    let mut display = Pixels(vec![0; 640 * 480]);
    mask.present(face, 1, 1, &mut display).unwrap();
    assert!(mask.scene().unwrap().pages() > 1);
    (mask, display)
}

fn release(mask: &mut NativeFaceMask, display: &mut Pixels) {
    mask.pointer_sample(400, 100, true, true, 10, display)
        .unwrap();
    mask.pointer_sample(150, 100, true, false, 11, display)
        .unwrap();
    let result = mask
        .pointer_sample(150, 100, false, false, 12, display)
        .unwrap();
    assert!(!matches!(result, NativeFaceMaskInput::Submitted { .. }));
}

#[test]
fn acknowledged_phases_finish_in_eight_steps_without_new_show_or_pixels() {
    let (mut mask, mut display) = prepare(false);
    let show = mask.show().unwrap().clone();
    let face = mask.scene().unwrap().face().clone();
    let allocated = mask.compositor.allocated_pixels();
    release(&mut mask, &mut display);
    assert_eq!(mask.scene().unwrap().page(), 1);
    assert!(mask.reading_settle_pending());
    let mut previous = display.0.clone();
    for phase in 1..=8 {
        assert!(mask.advance_reading_settle(&mut display).unwrap().is_some());
        assert_eq!(mask.reading_settle_pending(), phase != 8);
        assert_eq!(mask.show(), Some(&show));
        assert_eq!(mask.scene().unwrap().face(), &face);
        assert_eq!(mask.compositor.allocated_pixels(), allocated);
        assert_ne!(display.0, previous);
        previous.clone_from(&display.0);
    }
    assert!(mask.advance_reading_settle(&mut display).unwrap().is_none());
    let final_pixels = display.0.clone();
    mask.repaint(&mut display).unwrap();
    assert_eq!(display.0, final_pixels);
}

#[test]
fn reduced_motion_keeps_stitched_tracking_and_immediate_completion() {
    let (mut mask, mut display) = prepare(true);
    release(&mut mask, &mut display);
    assert_eq!(mask.scene().unwrap().page(), 1);
    assert!(!mask.reading_settle_pending());
    assert!(mask.advance_reading_settle(&mut display).unwrap().is_none());
}

#[test]
fn fresh_press_during_settle_finishes_local_reading_without_rearming_action() {
    let (mut mask, mut display) = prepare(false);
    let show = mask.show().unwrap().clone();
    release(&mut mask, &mut display);
    mask.advance_reading_settle(&mut display).unwrap();
    let result = mask
        .pointer_sample(200, 100, true, true, 20, &mut display)
        .unwrap();
    assert!(!matches!(result, NativeFaceMaskInput::Submitted { .. }));
    assert!(!mask.reading_settle_pending());
    assert_eq!(mask.show(), Some(&show));
    assert!(mask.advance_reading_settle(&mut display).unwrap().is_none());
    let result = mask
        .pointer_sample(200, 100, false, false, 21, &mut display)
        .unwrap();
    assert!(!matches!(result, NativeFaceMaskInput::Submitted { .. }));
}

#[test]
fn completed_pointer_entrance_consumes_a_displaced_drag_without_action() {
    let (mut mask, _, mut display) = super::gesture_tests::prepare();
    let (x, y) = super::gesture_tests::target(&mask);
    let show = mask.show().unwrap().clone();
    mask.pointer_sample(400, 100, true, true, 10, &mut display)
        .unwrap();
    mask.pointer_sample(200, 100, true, false, 11, &mut display)
        .unwrap();
    assert_ne!(mask.scene().unwrap().page_drag_offset(), 0);
    let result = mask.pointer(x, y, 12, &mut display).unwrap();
    assert!(matches!(result, NativeFaceMaskInput::Unchanged));
    assert_eq!(mask.scene().unwrap().page_drag_offset(), 0);
    assert_eq!(mask.show(), Some(&show));
}

#[test]
fn failed_settle_commit_revokes_the_render_session_without_retry() {
    struct FailedCommit<'a>(&'a mut Pixels);
    impl PixelTarget for FailedCommit<'_> {
        fn format(&self) -> crate::display::DisplayFormat {
            self.0.format()
        }
        fn write_pixel(
            &mut self,
            x: u32,
            y: u32,
            pixel: u32,
        ) -> Result<(), crate::display::DisplayError> {
            self.0.write_pixel(x, y, pixel)
        }
        fn commit_frame(&mut self) -> Result<(), crate::display::DisplayError> {
            Err(crate::display::DisplayError::Lost)
        }
    }
    let (mut mask, mut display) = prepare(false);
    release(&mut mask, &mut display);
    assert!(mask.reading_settle_pending());
    let result = mask.advance_reading_settle(&mut FailedCommit(&mut display));
    assert!(matches!(
        result,
        Err(NativeFaceMaskError::Compositor(
            crate::native_compositor::NativeCompositorError::Display(
                crate::display::DisplayError::Lost
            )
        ))
    ));
    assert!(mask.show().is_none());
    assert!(mask.session.is_none());
    assert!(!mask.interaction_admitted);
    assert!(!mask.reading_settle_pending());
    assert!(mask.advance_reading_settle(&mut display).unwrap().is_none());
}
