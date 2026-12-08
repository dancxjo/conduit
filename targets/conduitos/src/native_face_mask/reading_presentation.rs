//! Local reading pixels and finite presentation phases under one exact Show.
use super::*;

impl NativeFaceMask {
    /// Attach a caller's bounded presentation pump before the Mask is presented.
    /// Without a pump, release retains its immediate-completion behavior.
    pub fn set_reading_settle_enabled(&mut self, enabled: bool) -> Result<(), NativeFaceMaskError> {
        if self.scene.is_some() || self.session.is_some() {
            return Err(NativeFaceMaskError::InputUnavailable);
        }
        self.reading_settle_enabled = enabled;
        Ok(())
    }

    pub fn reading_settle_pending(&self) -> bool {
        self.session.is_some()
            && self
                .scene
                .as_ref()
                .is_some_and(NativeFaceScene::reading_settle_pending)
    }

    /// One presentation phase, never an input occurrence or Body action.
    /// The shared Scene owns interpolation and the finite completion bound.
    pub fn advance_reading_settle(
        &mut self,
        display: &mut impl PixelTarget,
    ) -> Result<Option<CompositionReceipt>, NativeFaceMaskError> {
        if !self.reading_settle_pending() {
            return Ok(None);
        }
        if !self.route_keyboard()? {
            self.cancel_pointer_gesture(display)?;
            return Err(NativeFaceMaskError::InputUnavailable);
        }
        let show = self.show().ok_or(NativeFaceMaskError::Face)?.clone();
        if !self
            .scene
            .as_mut()
            .ok_or(NativeFaceMaskError::Face)?
            .advance_reading_settle(&show)
            .map_err(NativeFaceMaskError::Scene)?
        {
            return Ok(None);
        }
        self.repaint(display).map(Some)
    }

    pub(super) fn repaint(
        &mut self,
        display: &mut impl PixelTarget,
    ) -> Result<CompositionReceipt, NativeFaceMaskError> {
        let result = self.repaint_reading(display);
        if result.is_err() {
            // A failed page pass cannot retain an earlier rendering session as
            // action authority, including through the direct submit entrance.
            self.session.take();
            self.interaction_admitted = false;
        }
        result
    }

    fn repaint_reading(
        &mut self,
        display: &mut impl PixelTarget,
    ) -> Result<CompositionReceipt, NativeFaceMaskError> {
        let show = self.show().ok_or(NativeFaceMaskError::Face)?.clone();
        let scene = self.scene.as_ref().ok_or(NativeFaceMaskError::Face)?;
        let presentation = scene.reading_presentation();
        // Pixels carry the page translation. Placement stays at the display's
        // original origin, at the exact admitted dimensions.
        self.compositor
            .place_surface(
                &self.surface_id,
                conduit_face::LayoutRect {
                    x: 0,
                    ..scene.page_drag_bounds()
                },
                0,
            )
            .map_err(NativeFaceMaskError::Compositor)?;
        let receipt = if presentation.base_x == 0 && presentation.adjacent.is_none() {
            let frame = scene.frame().map_err(NativeFaceMaskError::Scene)?;
            self.compositor
                .repaint_mask_surface(scene.face(), &show, &self.display_base_id, &frame.scene)
                .map_err(NativeFaceMaskError::Compositor)?
                .clone()
        } else {
            let offsets = [
                presentation.base_x,
                presentation.adjacent.map_or(0, |page| page.x),
            ];
            let count = if presentation.adjacent.is_some() {
                2
            } else {
                1
            };
            let overlay = scene.shelf_overlay().map_err(NativeFaceMaskError::Scene)?;
            let overlay = (!overlay.commands().is_empty()).then_some(&overlay);
            let mut frame_error = None;
            let result = self
                .compositor
                .repaint_mask_pages_with_overlay(
                    scene.face(),
                    &show,
                    &self.display_base_id,
                    &offsets[..count],
                    overlay,
                    |index, target| {
                        let page = if index == 0 {
                            presentation.base_page
                        } else {
                            presentation
                                .adjacent
                                .expect("second admitted reading page")
                                .page
                        };
                        let frame = scene.frame_at_page(page).map_err(|error| {
                            frame_error = Some(error);
                            crate::native_compositor::NativeCompositorError::Display(
                                crate::display::DisplayError::InvalidExtent,
                            )
                        })?;
                        target.render(&frame.scene, None)
                    },
                )
                .cloned();
            if let Some(error) = frame_error {
                return Err(NativeFaceMaskError::Scene(error));
            }
            result.map_err(NativeFaceMaskError::Compositor)?
        };
        self.compose_and_commit(display)?;
        if self
            .compositor
            .scanout_acknowledgement(&receipt, show.face_revision)
            .is_none()
        {
            return Err(NativeFaceMaskError::Face);
        }
        Ok(receipt)
    }
}
