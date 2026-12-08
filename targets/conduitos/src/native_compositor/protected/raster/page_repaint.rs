//! Stream page layers into the sole caller-owned staging lease before upload.
use super::*;
use crate::native_compositor::{PageRaster, page_raster};

impl NativeCompositor {
    pub fn repaint_mask_pages(
        &mut self,
        face: &Face,
        show: &MaskShow,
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
        self.validate_binding(&show.show, &show.show.target_subject, display)?;
        self.raster_with(
            face,
            &show.show,
            &show.show.target_subject,
            Mode::Repaint,
            |lease, expression, look| {
                page_raster::render_pages(lease, offsets, expression, look, false, overlay, render)
            },
        )
    }
}
