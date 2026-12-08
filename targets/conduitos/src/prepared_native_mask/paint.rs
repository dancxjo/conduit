//! Stream current neighboring pages into the original single raster allocation.
use super::*;
impl PreparedNativeMask {
    pub(super) fn compose(&mut self, display: &mut impl PixelTarget) -> Result<(), Error> {
        self.compositor
            .compose_frame(display)
            .map_err(Error::Compositor)?;
        display
            .commit_frame()
            .map_err(|e| Error::Compositor(NativeCompositorError::Display(e)))
    }
    /// Raster at most once per pending batch, then commit actual display output.
    /// Any render/upload/commit failure revokes the pending input session.
    pub fn flush(
        &mut self,
        images: &mut impl PreparedNativeMaskImages,
        display: &mut impl PixelTarget,
    ) -> Result<Option<CompositionReceipt>, Error> {
        let result = self.flush_inner(images, display);
        if result.is_err() {
            self.invalidate();
        }
        result
    }
    fn flush_inner(
        &mut self,
        images: &mut impl PreparedNativeMaskImages,
        display: &mut impl PixelTarget,
    ) -> Result<Option<CompositionReceipt>, Error> {
        if !self.repaint_pending() {
            return Ok(None);
        }
        let receipt = if self.dirty {
            let show = self.show().ok_or(Error::InputUnavailable)?.clone();
            let scene = self.scene.as_ref().ok_or(Error::InputUnavailable)?;
            let presentation = scene.reading_presentation();
            let offsets = [
                presentation.base_x,
                presentation.adjacent.map_or(0, |p| p.x),
            ];
            let count = if presentation.adjacent.is_some() {
                2
            } else {
                1
            };
            let resting = presentation.base_x == 0 && presentation.adjacent.is_none();
            let overlay = if resting {
                None
            } else {
                Some(scene.shelf_overlay().map_err(Error::Scene)?)
            };
            let overlay = overlay
                .as_ref()
                .filter(|overlay| !overlay.commands().is_empty());
            let mut scene_error = None;
            let receipt = self
                .compositor
                .repaint_mask_pages_with_overlay(
                    scene.face(),
                    &show,
                    &self.display_base,
                    &offsets[..count],
                    overlay,
                    |index, target| {
                        let page = if index == 0 {
                            presentation.base_page
                        } else {
                            presentation
                                .adjacent
                                .expect("admitted neighboring page")
                                .page
                        };
                        let frame = if resting {
                            scene.frame()
                        } else {
                            scene.frame_at_page(page)
                        }
                        .map_err(|error| {
                            scene_error = Some(error);
                            NativeCompositorError::Display(
                                crate::display::DisplayError::InvalidExtent,
                            )
                        })?;
                        images.with_frame(scene.face(), &show, &frame, |resolver| {
                            target.render(&frame.scene, resolver)
                        })
                    },
                )
                .cloned();
            if let Some(error) = scene_error {
                return Err(Error::Scene(error));
            }
            Some(receipt.map_err(Error::Compositor)?)
        } else {
            None
        };
        self.compose(display)?;
        if let Some(receipt) = &receipt {
            let revision = self
                .scene
                .as_ref()
                .ok_or(Error::InputUnavailable)?
                .face()
                .revision;
            if self
                .compositor
                .scanout_acknowledgement(receipt, revision)
                .is_none()
            {
                return Err(Error::Face);
            }
        }
        self.dirty = false;
        self.cursor_pending = false;
        Ok(receipt)
    }
}
