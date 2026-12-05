//! Explicit retirement of one exact acknowledged occurrence, keeping its pixels'
//! admitted allocation. This never loosens ordinary update revision ordering.
use super::{CompositionReceipt, CompositorAdmission, NativeCompositorError};
use conduit_core::HostBaseId;
use conduit_face::{Face, ManifestationLifecycle, MaskShow};

fn validate(
    face: &Face,
    show: &MaskShow,
    display: &HostBaseId,
    receipt: &CompositionReceipt,
    admission: &CompositorAdmission,
) -> Result<(), NativeCompositorError> {
    show.validate(face)
        .map_err(|_| NativeCompositorError::ManifestationInvalid)?;
    let m = &show.show;
    if m.lifecycle != ManifestationLifecycle::Available
        || display != &admission.display_base_id
        || receipt.display_base_id != *display
        || m.host_id != admission.host_id
        || m.boot_id != admission.boot_id
        || m.offer_generation != admission.offer_generation
        || m.presenter_implementation_id != admission.presenter_implementation_id
        || !admission.surface_ids.contains(&m.target_subject)
        || !admission.placement_ids.contains(&m.placement_id)
        || receipt.face_id != show.face_id
        || receipt.manifestation_id != m.manifestation_id
        || receipt.plan_id != m.plan_id
        || receipt.active_play_id != m.active_play_id
        || receipt.play_sequence != m.play_sequence
        || receipt.placement_id != m.placement_id
        || receipt.host_id != m.host_id
        || receipt.boot_id != m.boot_id
        || receipt.offer_generation != m.offer_generation
        || receipt.presenter_implementation_id != m.presenter_implementation_id
        || receipt.presenter_capability_id != m.presenter_capability_id
        || receipt.presenter_artifact_id != m.presenter_artifact_id
        || receipt.front_subject != m.front_subject
        || receipt.surface_id != m.target_subject
    {
        return Err(NativeCompositorError::StaleSurfaceBinding);
    }
    Ok(())
}

#[cfg(not(all(target_arch = "x86_64", target_os = "none")))]
impl super::NativeCompositor {
    /// Preparation only: caller first drains the old ordinary Mask Play and
    /// transfers its evidence. Clear this exact available Show's binding and
    /// acknowledgement without removing, resizing or allocating its raster.
    pub(crate) fn retire_mask_binding(
        &mut self,
        face: &Face,
        show: &MaskShow,
        display: &HostBaseId,
    ) -> Result<(), NativeCompositorError> {
        let index = self
            .surfaces
            .iter()
            .position(|s| s.surface_id == show.show.target_subject)
            .ok_or(NativeCompositorError::SurfaceNotAdmitted)?;
        let surface = &self.surfaces[index];
        validate(
            face,
            show,
            display,
            surface
                .receipt
                .as_ref()
                .ok_or(NativeCompositorError::StaleSurfaceBinding)?,
            &self.admission,
        )?;
        let binding = surface
            .binding
            .as_ref()
            .ok_or(NativeCompositorError::StaleSurfaceBinding)?;
        if !surface.input_ready
            || binding.manifestation_id != show.show.manifestation_id
            || binding.last_revision != show.face_revision
        {
            return Err(NativeCompositorError::StaleSurfaceBinding);
        }
        self.damage.add_layout(surface.bounds)?;
        let surface = &mut self.surfaces[index];
        surface.input_ready = false;
        surface.visible = false;
        surface.receipt = None;
        surface.binding = None;
        surface.raster_scene = None;
        surface.visual_expression = None;
        surface.visual_look = None;
        self.scanout_pixels = [0; super::MAX_COMPOSITOR_SURFACES];
        if self.focused_surface.as_deref() == Some(surface.surface_id.as_str()) {
            self.focused_surface = None;
        }
        Ok(())
    }
    #[cfg(test)]
    pub(crate) fn retained_buffer_identity(&self, id: &str) -> usize {
        self.surfaces
            .iter()
            .find(|s| s.surface_id == id)
            .unwrap()
            .buffer
            .pixels
            .as_ptr() as usize
    }
}
