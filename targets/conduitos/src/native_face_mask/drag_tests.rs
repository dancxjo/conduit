//! Composed pixels, capture and fixed admission during local page dragging.
use super::gesture_tests::prepare;
use super::*;
use alloc::{vec, vec::Vec};

pub(super) struct Pixels(pub(super) Vec<u32>);
impl PixelTarget for Pixels {
    fn format(&self) -> crate::display::DisplayFormat {
        super::tests::CountingDisplay::default().format()
    }
    fn write_pixel(
        &mut self,
        x: u32,
        y: u32,
        pixel: u32,
    ) -> Result<(), crate::display::DisplayError> {
        self.0[(y * 640 + x) as usize] = pixel;
        Ok(())
    }
}

fn first_page(mask: &mut NativeFaceMask, display: &mut impl PixelTarget) {
    while mask.scene().unwrap().page() > 0 {
        mask.scene.as_mut().unwrap().turn_page(false);
    }
    mask.repaint(display).unwrap();
}

#[test]
fn held_samples_translate_real_pixels_without_new_surface_or_show() {
    let (mut mask, _, _) = prepare();
    let mut display = Pixels(vec![0; 640 * 480]);
    first_page(&mut mask, &mut display);
    let show = mask.show().unwrap().clone();
    let face = mask.scene().unwrap().face().clone();
    let pixels = mask.compositor.allocated_pixels();
    let original = display.0.clone();
    mask.scene.as_mut().unwrap().turn_page(true);
    mask.repaint(&mut display).unwrap();
    let neighbor = display.0.clone();
    first_page(&mut mask, &mut display);
    mask.pointer_sample(400, 100, true, true, 100, &mut display)
        .unwrap();
    for (sequence, x, offset) in [(101, 360, -40), (102, 320, -80), (103, 300, -100)] {
        let result = mask
            .pointer_sample(x, 100, true, false, sequence, &mut display)
            .unwrap();
        assert!(matches!(result, NativeFaceMaskInput::Redrawn(_)));
        assert_eq!(mask.scene().unwrap().page_drag_offset(), offset);
        assert_eq!(mask.scene().unwrap().page(), 0);
        assert_eq!(mask.show(), Some(&show));
        assert_eq!(mask.scene().unwrap().face(), &face);
        assert_eq!(mask.compositor.allocated_pixels(), pixels);
        // Independent full-page rasters are the oracle. Compositor focus
        // borders belong to the single surface, not to either page's seam.
        let row = &display.0[250 * 640..251 * 640];
        let original_row = &original[250 * 640..251 * 640];
        let neighbor_row = &neighbor[250 * 640..251 * 640];
        let travel = (-offset) as usize;
        for (x, pixel) in row.iter().enumerate().take(639).skip(1) {
            let (source, source_x) = if x < 640 - travel {
                (original_row, x + travel)
            } else {
                (neighbor_row, x - (640 - travel))
            };
            if source_x != 0 && source_x != 639 {
                assert_eq!(*pixel, source[source_x], "stitched pixel x={x}");
            }
        }
    }
    // Below the 128-pixel commit threshold: release restores actual pixels.
    mask.pointer_sample(300, 100, false, false, 104, &mut display)
        .unwrap();
    assert_eq!(mask.scene().unwrap().page_drag_offset(), 0);
    assert_eq!(mask.scene().unwrap().page(), 0);
    assert_eq!(
        &display.0[250 * 640..251 * 640],
        &original[250 * 640..251 * 640]
    );
}

#[test]
fn reversing_across_uncovered_background_keeps_the_original_press_basis() {
    let (mut mask, _, mut display) = prepare();
    first_page(&mut mask, &mut display);
    mask.pointer_sample(400, 100, true, true, 100, &mut display)
        .unwrap();
    mask.pointer_sample(100, 100, true, false, 101, &mut display)
        .unwrap();
    assert_eq!(mask.scene().unwrap().page_drag_offset(), -300);
    // x=500 is outside the old translated surface's visible 0..340 extent.
    mask.pointer_sample(500, 100, true, false, 102, &mut display)
        .unwrap();
    assert_eq!(
        mask.scene().unwrap().page_drag_offset(),
        25,
        "first-page resistance"
    );
    mask.pointer_sample(200, 100, false, false, 103, &mut display)
        .unwrap();
    assert_eq!(mask.scene().unwrap().page(), 1);
    assert_eq!(mask.scene().unwrap().page_drag_offset(), 0);
}

#[test]
fn input_loss_cancellation_keyboard_and_new_show_restore_placement() {
    for cancellation in 0..5 {
        let (mut mask, _, mut display) = prepare();
        first_page(&mut mask, &mut display);
        mask.pointer_sample(400, 100, true, true, 100, &mut display)
            .unwrap();
        mask.pointer_sample(300, 100, true, false, 101, &mut display)
            .unwrap();
        assert_eq!(mask.scene().unwrap().page_drag_offset(), -100);
        match cancellation {
            0 => {
                mask.pointer_sample(640, 100, true, false, 102, &mut display)
                    .unwrap();
            }
            1 => mask.cancel_pointer_gesture(&mut display).unwrap(),
            2 => {
                mask.key(
                    KeyEvent::new(
                        43,
                        KeyTransition::Pressed,
                        conduit_human::KeyModifiers::NONE,
                    )
                    .unwrap(),
                    102,
                    &mut display,
                )
                .unwrap();
            }
            3 => {
                mask.show_local_notice("Refresh", &mut display).unwrap();
            }
            _ => {
                let face = mask.scene().unwrap().face().clone();
                mask.suspend().unwrap();
                mask.present(face, 2, 2, &mut display).unwrap();
            }
        }
        assert_eq!(mask.scene().unwrap().page_drag_offset(), 0);
        let result = mask
            .pointer_sample(200, 100, false, false, 103, &mut display)
            .unwrap();
        assert!(!matches!(result, NativeFaceMaskInput::Submitted { .. }));
        if cancellation == 3 {
            mask.scene.as_mut().unwrap().clear_local_notice();
            mask.repaint(&mut display).unwrap();
        }
        // A fresh press at the far right proves placement itself was restored,
        // independently of the local scene's offset field.
        assert!(matches!(
            mask.pointer_sample(639, 100, true, true, 104, &mut display)
                .unwrap(),
            NativeFaceMaskInput::Redrawn(_)
        ));
    }
}

#[test]
fn uncovered_background_cannot_acquire_a_fresh_press() {
    for fresh_x in [200, 500] {
        let (mut mask, _, mut display) = prepare();
        first_page(&mut mask, &mut display);
        mask.pointer_sample(400, 100, true, true, 100, &mut display)
            .unwrap();
        mask.pointer_sample(100, 100, true, false, 101, &mut display)
            .unwrap();
        assert_eq!(mask.scene().unwrap().page_drag_offset(), -300);
        assert!(matches!(
            mask.pointer_sample(fresh_x, 100, true, true, 102, &mut display)
                .unwrap(),
            NativeFaceMaskInput::Unchanged
        ));
        assert_eq!(mask.scene().unwrap().page_drag_offset(), 0);
        assert!(matches!(
            mask.pointer_sample(200, 100, false, false, 103, &mut display)
                .unwrap(),
            NativeFaceMaskInput::Unchanged
        ));
        assert_eq!(mask.scene().unwrap().page(), 0);
    }
}
