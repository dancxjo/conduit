//! Actual checked native Mask kernel and compositor with retained CPU pixels.
//! Host offers, Base, placement and authority are explicitly CPU fixtures, not
//! an installed Host, Body join, physical scanout, durable recorder or human proof.
use super::{NativeMaskPlayError, PreparedNativeMaskPlay};
use crate::{
    display::{DisplayError, DisplayFormat, PixelTarget},
    native_compositor::{CompositionReceipt, CompositorAdmission, NativeCompositor},
};
use alloc::vec::Vec;
use conduit_conduitos_mask_offer::{Adapter, NativeMaskStorageProfile, prepare_stage};
use conduit_core::{HostBaseId, HostId};
use conduit_environment_history::{HISTORY_SUBJECT, HistoryFaceWindow};
use conduit_face::{
    Face, FaceBasis, GraphicsCommandKind, GraphicsPaintRole, GraphicsScene, LayoutRect,
    ManifestationLifecycle, PreparedQuantitySeries,
};

mod common {
    use alloc::string::String;
    // Reuse the recorder's deterministic encoder fixture; no measurements are
    // reconstructed in this renderer proof. Path verified from this directory.
    include!("../../../../bodies/environment/history/tests/common/mod.rs");
}
const WIDTH: u32 = 640;
const HEIGHT: u32 = 360;
struct OwnedPixels {
    pixels: Vec<u32>,
    writes: u32,
    fail: bool,
}
impl OwnedPixels {
    fn prepare(fail: bool) -> Self {
        Self {
            pixels: vec![0; (WIDTH * HEIGHT) as usize],
            writes: 0,
            fail,
        }
    }
    fn at(&self, x: u16, y: u16) -> u32 {
        self.pixels[usize::from(y) * WIDTH as usize + usize::from(x)]
    }
}
impl PixelTarget for OwnedPixels {
    fn format(&self) -> DisplayFormat {
        DisplayFormat {
            width: WIDTH,
            height: HEIGHT,
            pitch: WIDTH * 4,
            bits_per_pixel: 32,
            red_shift: 16,
            green_shift: 8,
            blue_shift: 0,
        }
    }
    fn write_pixel(&mut self, x: u32, y: u32, pixel: u32) -> Result<(), DisplayError> {
        if self.fail {
            return Err(DisplayError::Lost);
        }
        if x >= WIDTH || y >= HEIGHT {
            return Err(DisplayError::InvalidExtent);
        }
        self.pixels[(y * WIDTH + x) as usize] = pixel;
        self.writes += 1;
        Ok(())
    }
}
fn history_face(revision: u64) -> Face {
    let mut history = common::prepared(1);
    history
        .read_next(&common::chunk(&[
            (1, 1000, true),
            (2, 2000, false),
            (4, 11000, true),
        ]))
        .unwrap();
    let fragment = history
        .series_contribution(common::basis(), HistoryFaceWindow::complete_chunk())
        .unwrap();
    Face::new_with_semantics(
        revision,
        FaceBasis {
            body_id: None,
            wake_id: None,
            source_document_id: Some("source/native-history-cpu-fixture".into()),
            checked_plot_id: Some(common::basis().checked_plot_id),
            expanded_plot_id: Some("expanded/native-history-cpu-fixture".into()),
            plan_id: Some(common::basis().plan_id),
            active_play_id: Some(common::basis().active_play_id),
            sign_ids: vec![],
        },
        fragment.subjects,
        fragment.relationships,
        fragment.properties,
        vec![],
        vec![],
        vec![],
    )
    .unwrap()
}
fn fixture(revision: u64) -> (Face, PreparedNativeMaskPlay, NativeCompositor) {
    // Existing canonical checked source/planner and Native Back definitions.
    // None is the existing explicit fixture Base, not discovered display custody.
    let stage = prepare_stage(
        Adapter::Native,
        &HostId::from("host/native-history-cpu-fixture"),
        &"boot/native-history-cpu-fixture".into(),
        1,
        None,
    )
    .unwrap();
    let face = history_face(revision);
    let pending = PreparedNativeMaskPlay::prepare_with_profile(
        &stage.planned_mask,
        &face,
        1,
        HISTORY_SUBJECT,
        "surface/native-history-cpu-fixture",
        HostBaseId::from("display/native-history-cpu-fixture"),
        NativeMaskStorageProfile::Standard,
    )
    .unwrap();
    let request = pending.renderer_request();
    let show = &request.prepared_show().show;
    let mut compositor = NativeCompositor::admitted(
        CompositorAdmission::new(
            show.host_id.clone(),
            show.boot_id.clone(),
            show.offer_generation,
            show.presenter_implementation_id.clone(),
            request.display_base_id().clone(),
            vec![show.placement_id.clone()],
            vec![show.target_subject.clone()],
        )
        .unwrap(),
    );
    compositor
        .admit_surface(
            &show.target_subject,
            LayoutRect {
                x: 0,
                y: 0,
                width: WIDTH as u16,
                height: HEIGHT as u16,
            },
            0,
        )
        .unwrap();
    (face, pending, compositor)
}
fn dots(scene: &GraphicsScene) -> Vec<LayoutRect> {
    scene
        .commands()
        .iter()
        .filter(|c| {
            c.kind == GraphicsCommandKind::Rect
                && c.paint == GraphicsPaintRole::Accent
                && c.bounds.width == 3
                && c.bounds.height == 3
        })
        .map(|c| c.bounds)
        .collect()
}
fn shared_scene(face: &Face, channel: usize) -> (GraphicsScene, usize) {
    let mut renderer = crate::native_face_scene::NativeFaceScene::prepare(
        face.clone(),
        WIDTH as u16,
        HEIGHT as u16,
    )
    .unwrap();
    let mut seen = 0;
    for _ in 0..renderer.pages() {
        let frame = renderer.frame().unwrap();
        assert_eq!(frame.face_id, &face.identity);
        assert_eq!(frame.revision, face.revision);
        let count = dots(&frame.scene).len() / 2;
        if channel < seen + count {
            return (frame.scene, (channel - seen) * 2);
        }
        seen += count;
        renderer.turn_page(true);
    }
    panic!("ordinary native pages did not contain the shared two-point history plot");
}
fn stage(
    pending: &PreparedNativeMaskPlay,
    compositor: &mut NativeCompositor,
) -> CompositionReceipt {
    stage_channel(pending, compositor, 0)
}
fn stage_channel(
    pending: &PreparedNativeMaskPlay,
    compositor: &mut NativeCompositor,
    channel: usize,
) -> CompositionReceipt {
    let request = pending.renderer_request();
    let (scene, _) = shared_scene(request.face(), channel);
    compositor
        .update_pending_mask_surface(
            request.face(),
            request.prepared_show(),
            request.display_base_id(),
            &scene,
        )
        .unwrap()
        .clone()
}
#[test]
fn history_dots_reach_retained_pixels_before_exact_native_show_kernel_completion() {
    for channel in 0..2 {
        history_channel_reaches_retained_pixels(channel);
    }
}
fn history_channel_reaches_retained_pixels(channel: usize) {
    let (face, pending, mut compositor) = fixture(1);
    let original = face.clone();
    assert_eq!(
        pending.renderer_request().prepared_show().show.lifecycle,
        ManifestationLifecycle::Prepared
    );
    let staged = stage_channel(&pending, &mut compositor, channel);
    assert!(
        compositor
            .scanout_acknowledgement(&staged, face.revision)
            .is_none()
    );
    assert!(
        compositor
            .focus_surface("surface/native-history-cpu-fixture")
            .is_err()
    );
    let field = ["temperature", "relative-humidity"][channel];
    let series = PreparedQuantitySeries::prepare(
        &face,
        &alloc::format!("environment-history/series/{field}"),
        64,
    )
    .unwrap();
    let expected = ["19.8°C", "59%"][channel];
    assert_eq!(
        series.samples()[0].value,
        Some(conduit_core::Quantity::parse_plot_literal(expected).unwrap())
    );
    assert_eq!(series.samples()[1].value, None);
    assert_eq!(series.samples()[2].gap_before, Some((3, 3)));
    let (scene, offset) = shared_scene(&face, channel);
    let points = dots(&scene);
    assert!((2..=4).contains(&points.len()));
    assert_eq!(points.len() % 2, 0);
    let mut pixels = OwnedPixels::prepare(false);
    let frame = compositor.compose_frame(&mut pixels).unwrap();
    assert_eq!(pixels.writes, WIDTH * HEIGHT);
    assert_eq!(frame.pixels_written, WIDTH * HEIGHT);
    assert_eq!(frame.surfaces_composed, 1);
    let first = points[offset];
    let last = points[offset + 1];
    assert!(last.x > first.x);
    assert_eq!(last.y, first.y);
    let y = first.y as u16 + 1;
    let point = pixels.at(first.x as u16 + 1, y);
    let failed_x = first.x + (last.x - first.x) / 10;
    let blank = pixels.at(failed_x as u16 + 1, y);
    assert_ne!(
        point, blank,
        "failed acquisition must remain absent, not plotted as a reading"
    );
    assert_eq!(pixels.at(last.x as u16 + 1, y), point);
    assert_eq!(
        pixels.at(((first.x + last.x) / 2) as u16, y),
        blank,
        "ordinary plot must not connect across a missing history sample"
    );
    assert!(
        compositor
            .scanout_acknowledgement(&staged, face.revision + 1)
            .is_none()
    );
    let ack = compositor
        .scanout_acknowledgement(&staged, face.revision)
        .unwrap();
    assert_eq!(ack.frame_sequence(), frame.frame_sequence);
    let session = pending.complete_render(&ack).unwrap();
    assert_eq!(
        session.show().show.lifecycle,
        ManifestationLifecycle::Available
    );
    assert_eq!(session.render_receipt().face_id, face.identity.as_str());
    assert_eq!(session.render_receipt().face_revision, face.revision);
    assert_eq!(
        session.render_receipt().scanout_pixels_written,
        pixels.writes
    );
    assert!(session.render_receipt().kernel_signs > 0);
    let receipt = session.close_without_input().unwrap();
    assert_eq!(receipt.face_id, staged.face_id.as_str());
    assert_eq!(receipt.mask_plan_id, staged.plan_id);
    assert_eq!(receipt.active_play_id, staged.active_play_id);
    assert_eq!(face, original);
}
#[test]
fn display_loss_has_no_ack_or_available_show_and_fails_pending_execution() {
    let (face, pending, mut compositor) = fixture(1);
    let staged = stage(&pending, &mut compositor);
    let mut pixels = OwnedPixels::prepare(true);
    assert!(matches!(
        compositor.compose_frame(&mut pixels),
        Err(crate::native_compositor::NativeCompositorError::Display(
            DisplayError::Lost
        ))
    ));
    assert_eq!(pixels.writes, 0);
    assert!(
        compositor
            .scanout_acknowledgement(&staged, face.revision)
            .is_none()
    );
    assert!(
        compositor
            .focus_surface("surface/native-history-cpu-fixture")
            .is_err()
    );
    assert_eq!(
        pending.renderer_request().prepared_show().show.lifecycle,
        ManifestationLifecycle::Prepared
    );
    assert_eq!(pending.fail(), NativeMaskPlayError::RendererFailed);
}
#[test]
fn scanout_of_another_face_revision_cannot_complete_the_pending_history_show() {
    let (face, pending, mut compositor) = fixture(1);
    let staged = stage(&pending, &mut compositor);
    compositor
        .compose_frame(&mut OwnedPixels::prepare(false))
        .unwrap();
    let ack = compositor
        .scanout_acknowledgement(&staged, face.revision)
        .unwrap();
    let (_, wrong_revision, _) = fixture(2);
    assert!(matches!(
        wrong_revision.complete_render(&ack),
        Err(NativeMaskPlayError::RendererMismatch)
    ));
    pending
        .complete_render(&ack)
        .unwrap()
        .close_without_input()
        .unwrap();
}
