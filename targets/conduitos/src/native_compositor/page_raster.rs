//! At most two streamed page rasters in one already admitted surface.
use super::NativeCompositorError;
use crate::display::{
    DisplayError, DisplayFormat, DisplayReceipt, ImageResolver, PixelTarget, RetainedPixelTarget,
};
use conduit_face::{AdmittedVisualExpression, GraphicsCommand, GraphicsScene, LookInfo};

/// One callback-scoped page. Original scene coordinates are clipped, then
/// translated into the existing raster; no raster or scene can escape here.
pub struct PageRaster<'a> {
    target: &'a mut dyn RetainedPixelTarget,
    offset: i16,
    expression: Option<&'a AdmittedVisualExpression>,
    look: Option<&'a LookInfo>,
    images_supported: bool,
    outcome: Option<Result<DisplayReceipt, NativeCompositorError>>,
}

impl PageRaster<'_> {
    /// Exactly one render is required per supplied page callback. Failed or
    /// repeated renders remain failed even if the callback catches the error.
    pub fn render(
        &mut self,
        scene: &GraphicsScene,
        images: Option<&dyn ImageResolver>,
    ) -> Result<(), NativeCompositorError> {
        if self.outcome.is_some() {
            self.outcome = Some(Err(NativeCompositorError::ServiceProtocol));
            return Err(NativeCompositorError::ServiceProtocol);
        }
        let outcome = self.render_inner(scene, images);
        self.outcome = Some(outcome);
        outcome.map(|_| ())
    }

    fn render_inner(
        &mut self,
        scene: &GraphicsScene,
        images: Option<&dyn ImageResolver>,
    ) -> Result<DisplayReceipt, NativeCompositorError> {
        // Revalidate the original page's image generations, including images
        // outside its visible strip. A cached identity grants no read lease.
        for command in scene.commands() {
            if let Some(key) = command.image_key() {
                if !self.images_supported {
                    return Err(DisplayError::ImageUnsupported.into());
                }
                images.ok_or(DisplayError::ImageUnsupported)?.resolve(key)?;
            }
        }
        let format = self.target.format().validate()?;
        let mut clipped = GraphicsScene::empty();
        for command in scene.commands() {
            if let Some(command) = clip(*command, format, self.offset) {
                clipped
                    .push(command)
                    .map_err(|_| DisplayError::InvalidExtent)?;
            }
        }
        let mut translated = TranslatedTarget {
            target: &mut *self.target,
            offset: self.offset,
            format,
        };
        #[cfg(feature = "native-compositor-core")]
        {
            let typography = super::paint::visual_look_typography(self.expression, self.look)?;
            let paint =
                |role| super::paint::visual_look_paint(format, role, self.expression, self.look);
            let scale = self
                .expression
                .map_or(100, |value| value.expression.text_scale_percent);
            Ok(if let Some(images) = images {
                crate::display::typography::render_scene_selected_with_images(
                    &mut translated,
                    &clipped,
                    |_, command| command.text_role().into(),
                    scale,
                    typography,
                    paint,
                    images,
                )?
            } else {
                crate::display::typography::render_scene_selected(
                    &mut translated,
                    &clipped,
                    |_, command| command.text_role().into(),
                    scale,
                    typography,
                    paint,
                )?
            })
        }
        #[cfg(not(feature = "native-compositor-core"))]
        {
            // These selected resources are checked by the core renderer when
            // present; the rescue renderer has its established fixed paint.
            let _ = (self.expression, self.look);
            Ok(if let Some(images) = images {
                crate::display::render_scene_with_images(&mut translated, &clipped, images)?
            } else {
                crate::display::render_scene(&mut translated, &clipped)?
            })
        }
    }
}

pub(super) fn render_pages(
    target: &mut dyn RetainedPixelTarget,
    offsets: &[i16],
    expression: Option<&AdmittedVisualExpression>,
    look: Option<&LookInfo>,
    images_supported: bool,
    overlay: Option<&GraphicsScene>,
    mut render: impl FnMut(usize, &mut PageRaster<'_>) -> Result<(), NativeCompositorError>,
) -> Result<DisplayReceipt, NativeCompositorError> {
    check_offsets(offsets)?;
    let mut receipt = DisplayReceipt::default();
    for index in 0..offsets.len() + usize::from(overlay.is_some()) {
        let mut page = PageRaster {
            target: &mut *target,
            offset: offsets.get(index).copied().unwrap_or(0),
            expression,
            look,
            images_supported,
            outcome: None,
        };
        if let Some(overlay) = overlay.filter(|_| index == offsets.len()) {
            page.render(overlay, None)?;
        } else {
            render(index, &mut page)?;
        }
        let rendered = page
            .outcome
            .ok_or(NativeCompositorError::ServiceProtocol)??;
        receipt.commands = receipt
            .commands
            .checked_add(rendered.commands)
            .ok_or(DisplayError::InvalidExtent)?;
        receipt.pixels_written = receipt
            .pixels_written
            .checked_add(rendered.pixels_written)
            .ok_or(DisplayError::InvalidExtent)?;
    }
    Ok(receipt)
}

pub(super) fn check_offsets(offsets: &[i16]) -> Result<(), NativeCompositorError> {
    if !(1..=2).contains(&offsets.len()) {
        return Err(NativeCompositorError::InvalidBounds);
    }
    Ok(())
}

fn clip(
    mut command: GraphicsCommand,
    format: DisplayFormat,
    offset: i16,
) -> Option<GraphicsCommand> {
    let left = i32::from(command.clip.x).max(0).max(-i32::from(offset));
    let right = (i32::from(command.clip.x) + i32::from(command.clip.width))
        .min(format.width as i32)
        .min(format.width as i32 - i32::from(offset));
    let top = i32::from(command.clip.y).max(0);
    let bottom =
        (i32::from(command.clip.y) + i32::from(command.clip.height)).min(format.height as i32);
    if left >= right || top >= bottom {
        return None;
    }
    // Very wide admitted rasters can have a visible origin beyond i16. Keep
    // their original clip: the target below still enforces the exact viewport.
    if let (Ok(x), Ok(y)) = (i16::try_from(left), i16::try_from(top)) {
        command.clip = conduit_face::LayoutRect {
            x,
            y,
            width: (right - left) as u16,
            height: (bottom - top) as u16,
        };
    }
    Some(command)
}

struct TranslatedTarget<'a> {
    target: &'a mut dyn RetainedPixelTarget,
    offset: i16,
    // Validated once for the exclusive page borrow. Its dimensions cannot
    // change while this wrapper owns the target; pixel operations reuse them.
    format: DisplayFormat,
}
impl TranslatedTarget<'_> {
    fn destination(&self, x: u32, y: u32) -> Result<Option<u32>, DisplayError> {
        let format = self.format;
        if x >= format.width || y >= format.height {
            return Err(DisplayError::InvalidExtent);
        }
        let x = i64::from(x) + i64::from(self.offset);
        Ok((0..i64::from(format.width))
            .contains(&x)
            .then_some(x as u32))
    }
}
impl PixelTarget for TranslatedTarget<'_> {
    fn format(&self) -> DisplayFormat {
        self.format
    }
    fn write_pixel(&mut self, x: u32, y: u32, pixel: u32) -> Result<(), DisplayError> {
        if let Some(x) = self.destination(x, y)? {
            self.target.write_pixel(x, y, pixel)?;
        }
        Ok(())
    }
    fn write_span(&mut self, x: u32, y: u32, pixels: &[u32]) -> Result<(), DisplayError> {
        if pixels.is_empty() {
            return Ok(());
        }
        let format = self.format;
        let count = u32::try_from(pixels.len()).map_err(|_| DisplayError::InvalidExtent)?;
        if y >= format.height || x.checked_add(count).is_none_or(|end| end > format.width) {
            return Err(DisplayError::InvalidExtent);
        }
        let start = i64::from(x) + i64::from(self.offset);
        let left = start.max(0);
        let right = (start + i64::from(count)).min(i64::from(format.width));
        if left < right {
            self.target.write_span(
                left as u32,
                y,
                &pixels[(left - start) as usize..(right - start) as usize],
            )?;
        }
        Ok(())
    }
}
impl RetainedPixelTarget for TranslatedTarget<'_> {
    fn read_pixel(&self, x: u32, y: u32) -> Result<u32, DisplayError> {
        self.destination(x, y)?
            .map_or(Ok(0), |x| self.target.read_pixel(x, y))
    }
}

#[cfg(all(
    test,
    feature = "native-compositor-core",
    not(all(target_arch = "x86_64", target_os = "none"))
))]
mod tests;
