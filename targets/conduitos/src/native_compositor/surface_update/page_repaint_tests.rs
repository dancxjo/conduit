//! One current Show and one pixel admission across the whole stitched repaint.
use super::*;
use crate::display::{ImageResolver, OpaqueRgbaImage};
use conduit_face::{GraphicsCommand, GraphicsImageKey, GraphicsPaintRole, GraphicsShapeStyle};

struct DeniedImage;
impl ImageResolver for DeniedImage {
    fn resolve(&self, _: GraphicsImageKey) -> Result<OpaqueRgbaImage<'_>, DisplayError> {
        Err(DisplayError::ImageAccessDenied)
    }
}
fn scene() -> GraphicsScene {
    let extent = super::super::metric_consumer_tests::extent();
    let mut scene = GraphicsScene::empty();
    scene
        .push(
            GraphicsCommand::rect(
                extent,
                extent,
                GraphicsPaintRole::Accent,
                GraphicsShapeStyle::Fill,
            )
            .unwrap(),
        )
        .unwrap();
    scene
}
#[test]
fn page_pair_keeps_pixel_admission_and_requires_a_fresh_scanout_acknowledgement() {
    let (face, show, _, mut compositor) = super::super::metric_consumer_tests::setup(16);
    let base = compositor.admission().display_base_id.clone();
    let initial = compositor
        .update_pending_mask_surface(&face, &show, &base, &scene())
        .unwrap()
        .clone();
    let mut display = SurfaceBuffer::new(256, 128).unwrap();
    compositor.compose_frame(&mut display).unwrap();
    assert!(
        compositor
            .scanout_acknowledgement(&initial, face.revision)
            .is_some()
    );
    let available = show
        .transition(ManifestationLifecycle::Available, "sign/available".into())
        .unwrap();
    let allocated = compositor.allocated_pixels();
    let receipt = compositor
        .repaint_mask_pages(&face, &available, &base, &[-64, 192], |_, page| {
            page.render(&scene(), None)
        })
        .unwrap()
        .clone();
    assert_eq!(compositor.allocated_pixels(), allocated);
    assert_eq!(receipt.manifestation_id, initial.manifestation_id);
    assert_eq!(receipt.face_id, face.identity);
    assert!(
        compositor
            .scanout_acknowledgement(&receipt, face.revision)
            .is_none()
    );
    compositor.compose_frame(&mut display).unwrap();
    assert!(
        compositor
            .scanout_acknowledgement(&receipt, face.revision)
            .is_some()
    );
}
#[test]
fn second_page_image_failure_retires_prior_pixels_even_when_callback_catches_it() {
    let (face, show, _, mut compositor) = super::super::metric_consumer_tests::setup(16);
    let base = compositor.admission().display_base_id.clone();
    let initial = compositor
        .update_pending_mask_surface(&face, &show, &base, &scene())
        .unwrap()
        .clone();
    let mut display = SurfaceBuffer::new(256, 128).unwrap();
    compositor.compose_frame(&mut display).unwrap();
    let available = show
        .transition(ManifestationLifecycle::Available, "sign/available".into())
        .unwrap();
    let mut image = GraphicsScene::empty();
    let extent = super::super::metric_consumer_tests::extent();
    image
        .push(
            GraphicsCommand::image(
                extent,
                extent,
                GraphicsImageKey::new([1; 32], [2; 32]).unwrap(),
            )
            .unwrap(),
        )
        .unwrap();
    let denied = DeniedImage;
    let error = compositor
        .repaint_mask_pages(&face, &available, &base, &[-64, 192], |index, page| {
            if index == 0 {
                page.render(&scene(), None)?;
            } else {
                let _ = page.render(&image, Some(&denied));
            }
            Ok(())
        })
        .unwrap_err();
    assert_eq!(
        error,
        NativeCompositorError::Display(DisplayError::ImageAccessDenied)
    );
    assert_eq!(compositor.receipts().count(), 0);
    assert!(
        compositor
            .scanout_acknowledgement(&initial, face.revision)
            .is_none()
    );
    assert!(matches!(
        compositor.route_pointer(1, 1, false).unwrap(),
        crate::native_compositor::InputRoute::NoTarget
    ));
}
