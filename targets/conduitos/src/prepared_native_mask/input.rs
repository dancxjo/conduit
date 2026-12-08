//! Ordered bounded local observations; raster feedback is explicitly flushed.
use super::*;
use crate::{native_compositor::InputRoute, native_face_scene::FaceSceneInput};
use conduit_human::{KeyEvent, KeyTransition};
impl PreparedNativeMask {
    pub(super) fn keyboard_ready(&self) -> Result<bool, Error> {
        let show = self.show().ok_or(Error::InputUnavailable)?;
        Ok(matches!(
            self.compositor
                .route_keyboard(&show.show.manifestation_id)
                .map_err(Error::Compositor)?,
            InputRoute::Delivered(_)
        ))
    }
    /// Process one actual sample. Caller preserves physical edges and sequence;
    /// this owner never fabricates an occurrence or polls a device.
    pub fn pointer_sample(
        &mut self,
        x: u32,
        y: u32,
        pressed: bool,
        press_edge: bool,
        sequence: u64,
    ) -> Result<FaceSceneInput, Error> {
        if !self.keyboard_ready()? {
            return Err(Error::InputUnavailable);
        }
        let (scene_x, scene_y) = (
            i16::try_from(x).unwrap_or(-1),
            i16::try_from(y).unwrap_or(-1),
        );
        if press_edge
            && self.scene.as_ref().is_some_and(|scene| {
                (scene.page_drag_offset() != 0 || scene.reading_settle_pending())
                    && !scene.views_contact(scene_x, scene_y)
            })
        {
            return Ok(if self.cancel_pointer_gesture()? {
                FaceSceneInput::Changed
            } else {
                FaceSceneInput::Unchanged
            });
        }
        let route = self
            .compositor
            .route_pointer(x, y, press_edge)
            .map_err(Error::Compositor)?;
        self.cursor_pending = true;
        let show = self.session.as_ref().ok_or(Error::InputUnavailable)?.show();
        match route {
            InputRoute::Delivered(route) => {
                self.compositor
                    .validate_pointer_route(&route)
                    .map_err(Error::Compositor)?;
                if route.manifestation_id != show.show.manifestation_id {
                    return Err(Error::InputUnavailable);
                }
            }
            InputRoute::NoTarget => {
                self.cancel_pointer_gesture()?;
                return Ok(FaceSceneInput::Unchanged);
            }
        }
        let scene = self.scene.as_mut().ok_or(Error::InputUnavailable)?;
        if press_edge {
            self.dirty |= scene.clear_local_notice();
        }
        let result = scene
            .pointer_sample(scene_x, scene_y, pressed, press_edge, show, sequence)
            .map_err(Error::Scene)?;
        if !matches!(result, FaceSceneInput::Unchanged) {
            self.dirty = true;
        }
        Ok(result)
    }
    pub fn hide_pointer(&mut self) -> Result<(), Error> {
        self.cursor_pending |= self.compositor.hide_cursor().map_err(Error::Compositor)?;
        Ok(())
    }
    pub fn key(&mut self, event: KeyEvent, sequence: u64) -> Result<FaceSceneInput, Error> {
        if !self.keyboard_ready()? {
            return Err(Error::InputUnavailable);
        }
        let show = self.session.as_ref().ok_or(Error::InputUnavailable)?.show();
        let scene = self.scene.as_mut().ok_or(Error::InputUnavailable)?;
        self.dirty |= scene.cancel_pointer_gesture();
        if event.transition() == KeyTransition::Pressed && !(0xe0..=0xe7).contains(&event.usage()) {
            self.dirty |= scene.clear_local_notice();
        }
        let result = scene.key(event, show, sequence).map_err(Error::Scene)?;
        if !matches!(result, FaceSceneInput::Unchanged) {
            self.dirty = true;
        }
        Ok(result)
    }
    pub fn cancel_pointer_gesture(&mut self) -> Result<bool, Error> {
        self.session.as_ref().ok_or(Error::InputUnavailable)?;
        let changed = self
            .scene
            .as_mut()
            .ok_or(Error::InputUnavailable)?
            .cancel_pointer_gesture();
        self.dirty |= changed;
        Ok(changed)
    }
    /// Present only ordinary local input refusals under the same exact Show.
    /// Identity, unknown-control and renderer failures remain distinct errors.
    /// Caller flushes this bounded notice once at its presentation boundary.
    pub fn present_local_refusal(&mut self, reason: FaceSceneError) -> Result<bool, Error> {
        if !matches!(
            reason,
            FaceSceneError::UnavailableAction
                | FaceSceneError::UnsupportedInput
                | FaceSceneError::InputBound
                | FaceSceneError::IncompleteInput
        ) {
            return Ok(false);
        }
        if !self.keyboard_ready()? {
            return Err(Error::InputUnavailable);
        }
        let notice = crate::native_face_mask::refusal_notice(reason).ok_or(Error::Scene(reason))?;
        let scene = self.scene.as_mut().ok_or(Error::InputUnavailable)?;
        scene.set_local_notice(notice).map_err(Error::Scene)?;
        scene.cancel_pointer_gesture();
        self.dirty = true;
        Ok(true)
    }

    /// At most one shared Scene phase. No loop, clock or input sequence change.
    /// Caller flushes the resulting pending pixels in its bounded foreground pump.
    pub fn advance_reading_settle(&mut self) -> Result<bool, Error> {
        // A phase may advance only after the preceding pixels were committed.
        if self.repaint_pending() || !self.reading_settle_pending() {
            return Ok(false);
        }
        if !self.keyboard_ready()? {
            return Err(Error::InputUnavailable);
        }
        let show = self.session.as_ref().ok_or(Error::InputUnavailable)?.show();
        let changed = self
            .scene
            .as_mut()
            .ok_or(Error::InputUnavailable)?
            .advance_reading_settle(show)
            .map_err(Error::Scene)?;
        self.dirty |= changed;
        Ok(changed)
    }
}
