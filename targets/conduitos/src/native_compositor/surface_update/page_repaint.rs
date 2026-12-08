//! Stream bounded page views through the existing raster custody transaction.
use super::*;
use crate::native_compositor::{PageRaster, page_raster};

impl NativeCompositor {
    /// Render one or two original-size pages into the same admitted raster.
    /// Offsets affect pixels only; the acknowledged Face/Show is unchanged.
    pub fn repaint_mask_pages(
        &mut self,
        face: &Face,
        show: &conduit_face::MaskShow,
        display: &HostBaseId,
        offsets: &[i16],
        render: impl FnMut(usize, &mut PageRaster<'_>) -> Result<(), NativeCompositorError>,
    ) -> Result<&CompositionReceipt, NativeCompositorError> {
        self.repaint_mask_pages_with_overlay(face, show, display, offsets, None, render)
    }

    /// Paint optional fixed chrome after the translated pages in one raster update.
    pub(crate) fn repaint_mask_pages_with_overlay(
        &mut self,
        face: &Face,
        show: &conduit_face::MaskShow,
        display: &HostBaseId,
        offsets: &[i16],
        overlay: Option<&conduit_face::GraphicsScene>,
        render: impl FnMut(usize, &mut PageRaster<'_>) -> Result<(), NativeCompositorError>,
    ) -> Result<&CompositionReceipt, NativeCompositorError> {
        page_raster::check_offsets(offsets)?;
        show.validate(face)
            .map_err(|_| NativeCompositorError::ManifestationInvalid)?;
        if show.show.lifecycle != ManifestationLifecycle::Available {
            return Err(NativeCompositorError::StaleIdentity);
        }
        self.validate_surface_binding(&show.show, &show.show.target_subject, display)?;
        self.raster_surface_with(
            face,
            &show.show,
            &show.show.target_subject,
            display,
            None,
            RasterMode::Repaint,
            |buffer, _, expression, look| {
                buffer.clear();
                page_raster::render_pages(buffer, offsets, expression, look, true, overlay, render)
            },
        )
    }
}

#[cfg(all(test, feature = "native-compositor-core"))]
#[path = "page_repaint_tests.rs"]
mod tests;
