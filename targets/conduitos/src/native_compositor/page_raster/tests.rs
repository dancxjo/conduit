//! Pixel oracles use independent complete rasters, not translated commands.
use super::*;
use crate::native_compositor::surface_buffer::SurfaceBuffer;
use conduit_face::{
    GraphicsPaintRole as Paint, GraphicsPath, GraphicsPoint, GraphicsPolyline, GraphicsShapeStyle,
};

fn rect(x: i16, y: i16, width: u16, height: u16) -> conduit_face::LayoutRect {
    conduit_face::LayoutRect {
        x,
        y,
        width,
        height,
    }
}
fn scene(neighbor: bool) -> GraphicsScene {
    let extent = rect(0, 0, 64, 40);
    let mut scene = GraphicsScene::empty();
    scene
        .push(
            GraphicsCommand::rect(
                extent,
                extent,
                if neighbor {
                    Paint::Surface
                } else {
                    Paint::Background
                },
                GraphicsShapeStyle::Fill,
            )
            .unwrap(),
        )
        .unwrap();
    scene
        .push(
            GraphicsCommand::rect(
                rect(8, 4, 43, 27),
                extent,
                Paint::Accent,
                GraphicsShapeStyle::RoundedFill,
            )
            .unwrap(),
        )
        .unwrap();
    scene
        .push(
            GraphicsCommand::path(
                GraphicsPath::new(&[
                    GraphicsPoint::new(3, 10).unwrap(),
                    GraphicsPoint::new(54, 10).unwrap(),
                    GraphicsPoint::new(54, 35).unwrap(),
                ])
                .unwrap(),
                extent,
                Paint::Danger,
            )
            .unwrap(),
        )
        .unwrap();
    scene
        .push(
            GraphicsCommand::polyline(
                GraphicsPolyline::new(&[
                    GraphicsPoint::new(4, 34).unwrap(),
                    GraphicsPoint::new(31, 5).unwrap(),
                    GraphicsPoint::new(60, 32).unwrap(),
                ])
                .unwrap(),
                extent,
                Paint::Success,
            )
            .unwrap(),
        )
        .unwrap();
    scene
        .push(
            GraphicsCommand::text(
                rect(5, 9, 53, 24),
                extent,
                Paint::Foreground,
                if neighbor { "Next" } else { "Page" },
            )
            .unwrap(),
        )
        .unwrap();
    scene
}
fn full(scene: &GraphicsScene) -> SurfaceBuffer {
    let mut target = SurfaceBuffer::new(64, 40).unwrap();
    let format = target.format();
    crate::display::typography::render_scene_selected(
        &mut target,
        scene,
        |_, command| command.text_role().into(),
        100,
        super::super::paint::visual_look_typography(None, None).unwrap(),
        |role| super::super::paint::visual_look_paint(format, role, None, None),
    )
    .unwrap();
    target
}
#[test]
fn stitched_paths_text_and_coverage_match_cropped_complete_pages_in_both_directions() {
    let pages = [scene(false), scene(true)];
    let expected = [full(&pages[0]), full(&pages[1])];
    for offsets in [[-16, 48], [16, -48], [-63, 1], [63, -1], [0, 64], [-64, 0]] {
        let mut target = SurfaceBuffer::new(64, 40).unwrap();
        render_pages(&mut target, &offsets, None, None, true, None, |i, page| {
            page.render(&pages[i], None)
        })
        .unwrap();
        for y in 0..40usize {
            for x in 0..64usize {
                let (index, local_x) = offsets
                    .iter()
                    .enumerate()
                    .find_map(|(i, &offset)| {
                        let local = x as i32 - i32::from(offset);
                        (0..64).contains(&local).then_some((i, local as usize))
                    })
                    .unwrap();
                assert_eq!(
                    target.pixels[y * 64 + x],
                    expected[index].pixels[y * 64 + local_x],
                    "offsets={offsets:?}, x={x}, y={y}"
                );
            }
        }
    }
}
#[test]
fn fixed_chrome_is_composited_over_both_translated_pages() {
    let pages = [scene(false), scene(true)];
    let mut overlay = GraphicsScene::empty();
    overlay
        .push(
            GraphicsCommand::rect(
                rect(27, 35, 10, 4),
                rect(0, 0, 64, 40),
                Paint::Success,
                GraphicsShapeStyle::Fill,
            )
            .unwrap(),
        )
        .unwrap();
    let expected = full(&overlay);
    for split in [1, 28, 32, 36, 63] {
        let mut target = SurfaceBuffer::new(64, 40).unwrap();
        render_pages(
            &mut target,
            &[split - 64, split],
            None,
            None,
            true,
            Some(&overlay),
            |index, page| page.render(&pages[index], None),
        )
        .unwrap();
        for y in 35..39 {
            for x in 27..37 {
                assert_eq!(target.pixels[y * 64 + x], expected.pixels[y * 64 + x]);
            }
        }
    }
}

#[test]
fn translated_spans_clip_once_and_keep_source_and_destination_bounds_distinct() {
    let mut target = SurfaceBuffer::new(5, 2).unwrap();
    let format = target.format();
    {
        let mut view = TranslatedTarget {
            target: &mut target,
            offset: -2,
            format,
        };
        view.write_span(0, 1, &[1, 2, 3, 4, 5]).unwrap();
        assert_eq!(view.read_pixel(2, 1), Ok(3));
        assert_eq!(view.read_pixel(0, 1), Ok(0));
        assert_eq!(
            view.write_span(4, 1, &[1, 2]),
            Err(DisplayError::InvalidExtent)
        );
        view.write_span(u32::MAX, u32::MAX, &[]).unwrap();
    }
    assert_eq!(&target.pixels[5..], &[3, 4, 5, 0, 0]);
}
#[test]
fn callback_must_render_once_and_cannot_swallow_a_render_failure() {
    let mut target = SurfaceBuffer::new(64, 40).unwrap();
    assert_eq!(
        render_pages(&mut target, &[], None, None, true, None, |_, _| Ok(())),
        Err(NativeCompositorError::InvalidBounds)
    );
    assert_eq!(
        render_pages(&mut target, &[0, 0, 0], None, None, true, None, |_, _| Ok(
            ()
        )),
        Err(NativeCompositorError::InvalidBounds)
    );
    assert_eq!(
        render_pages(&mut target, &[0], None, None, true, None, |_, _| Ok(())),
        Err(NativeCompositorError::ServiceProtocol)
    );
    let page_scene = scene(false);
    assert_eq!(
        render_pages(&mut target, &[0], None, None, true, None, |_, page| {
            page.render(&page_scene, None)?;
            let _ = page.render(&page_scene, None);
            Ok(())
        }),
        Err(NativeCompositorError::ServiceProtocol)
    );
}

/// Four opaque colors make image cropping and channel order visible without
/// retaining an external photo. The 4x2 source center-covers the 64x40 target
/// using three columns and both rows; a 2x2 source would retain only one row.
/// Consumed only by the seam oracle below.
struct QuarterColorImage;
impl ImageResolver for QuarterColorImage {
    fn resolve(
        &self,
        key: conduit_face::GraphicsImageKey,
    ) -> Result<crate::display::OpaqueRgbaImage<'_>, DisplayError> {
        if key != conduit_face::GraphicsImageKey::new([1; 32], [2; 32]).unwrap() {
            return Err(DisplayError::ImageUnavailable);
        }
        static PIXELS: [u8; 32] = [
            177, 9, 21, 255, 177, 9, 21, 255, 3, 83, 17, 255, 3, 83, 17, 255, 4, 5, 139, 255, 4, 5,
            139, 255, 190, 170, 125, 255, 190, 170, 125, 255,
        ];
        crate::display::OpaqueRgbaImage::prepare(4, 2, &PIXELS)
    }
}

#[test]
fn image_to_text_seam_matches_independent_complete_image_sampling_in_both_directions() {
    let extent = rect(0, 0, 64, 40);
    let mut photo = GraphicsScene::empty();
    photo
        .push(
            GraphicsCommand::image(
                extent,
                extent,
                conduit_face::GraphicsImageKey::new([1; 32], [2; 32]).unwrap(),
            )
            .unwrap(),
        )
        .unwrap();
    let text = scene(true);
    let images = QuarterColorImage;
    let mut full_photo = SurfaceBuffer::new(64, 40).unwrap();
    let format = full_photo.format();
    crate::display::typography::render_scene_selected_with_images(
        &mut full_photo,
        &photo,
        |_, command| command.text_role().into(),
        100,
        super::super::paint::visual_look_typography(None, None).unwrap(),
        |role| super::super::paint::visual_look_paint(format, role, None, None),
        &images,
    )
    .unwrap();
    assert!(full_photo.pixels.contains(&format.pixel(177, 9, 21)));
    assert!(full_photo.pixels.contains(&format.pixel(4, 5, 139)));
    assert!(full_photo.pixels.contains(&format.pixel(3, 83, 17)));
    assert!(full_photo.pixels.contains(&format.pixel(190, 170, 125)));
    let originals = [full_photo, full(&text)];
    let pages = [&photo, &text];
    for reverse in [false, true] {
        for distance in [1i16, 7, 32, 63, 64] {
            let offsets = if reverse {
                [distance, distance - 64]
            } else {
                [-distance, 64 - distance]
            };
            let order = if reverse { [1, 0] } else { [0, 1] };
            let mut actual = SurfaceBuffer::new(64, 40).unwrap();
            render_pages(&mut actual, &offsets, None, None, true, None, |i, page| {
                page.render(pages[order[i]], Some(&images))
            })
            .unwrap();
            for y in 0..40usize {
                for x in 0..64usize {
                    let (page, local_x) = offsets
                        .iter()
                        .enumerate()
                        .find_map(|(i, &offset)| {
                            let source_x = x as i32 - i32::from(offset);
                            (0..64)
                                .contains(&source_x)
                                .then_some((i, source_x as usize))
                        })
                        .unwrap();
                    assert_eq!(
                        actual.pixels[y * 64 + x],
                        originals[order[page]].pixels[y * 64 + local_x],
                        "reverse={reverse}, distance={distance}, x={x}, y={y}"
                    );
                }
            }
        }
    }
}

#[test]
fn translated_pixel_reads_and_writes_reuse_one_validated_target_format() {
    struct CountingFormat {
        pixels: SurfaceBuffer,
        reads: core::cell::Cell<usize>,
    }
    impl PixelTarget for CountingFormat {
        fn format(&self) -> DisplayFormat {
            self.reads.set(self.reads.get() + 1);
            self.pixels.format()
        }
        fn write_pixel(&mut self, x: u32, y: u32, pixel: u32) -> Result<(), DisplayError> {
            self.pixels.write_pixel(x, y, pixel)
        }
        fn write_span(&mut self, x: u32, y: u32, pixels: &[u32]) -> Result<(), DisplayError> {
            self.pixels.write_span(x, y, pixels)
        }
    }
    impl RetainedPixelTarget for CountingFormat {
        fn read_pixel(&self, x: u32, y: u32) -> Result<u32, DisplayError> {
            self.pixels.read_pixel(x, y)
        }
    }
    let mut target = CountingFormat {
        pixels: SurfaceBuffer::new(5, 2).unwrap(),
        reads: core::cell::Cell::new(0),
    };
    let format = target.format().validate().unwrap();
    {
        let mut view = TranslatedTarget {
            target: &mut target,
            offset: 1,
            format,
        };
        assert_eq!(view.format(), format);
        view.write_pixel(0, 1, 0x123456).unwrap();
        assert_eq!(view.read_pixel(0, 1), Ok(0x123456));
        view.write_span(0, 0, &[11, 12, 13, 14, 15]).unwrap();
        view.write_pixel(4, 0, 99).unwrap();
        assert_eq!(view.read_pixel(4, 0), Ok(0));
    }
    assert_eq!(target.reads.get(), 1);
    assert_eq!(&target.pixels.pixels[..5], &[0, 11, 12, 13, 14]);
}
