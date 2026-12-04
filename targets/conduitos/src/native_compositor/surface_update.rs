//! Exact retained raster staging, separately from successful scanout.
use super::*;
#[cfg(feature = "native-compositor-core")]
use crate::display::PixelTarget;

#[derive(Clone, Copy, Eq, PartialEq)]
enum RasterMode {
    Available,
    Pending,
    Repaint,
}

impl NativeCompositor {
    pub fn update_surface(
        &mut self,
        face: &Face,
        manifestation: &Manifestation,
        plan: &Plan,
        surface_id: &str,
        display_base_id: &HostBaseId,
        scene: &GraphicsScene,
    ) -> Result<&CompositionReceipt, NativeCompositorError> {
        self.validate_manifestation(face, manifestation, plan, surface_id, display_base_id)?;
        self.raster_surface(
            face,
            manifestation,
            surface_id,
            display_base_id,
            scene,
            (RasterMode::Available, None),
        )
    }
    /// Stage a still-pending ordinary Mask renderer, without granting input ownership.
    /// Only successfully composed surface pixels may enable input and mint scanout evidence.
    pub fn update_pending_mask_surface(
        &mut self,
        face: &Face,
        show: &conduit_face::MaskShow,
        display_base_id: &HostBaseId,
        scene: &GraphicsScene,
    ) -> Result<&CompositionReceipt, NativeCompositorError> {
        show.validate(face)
            .map_err(|_| NativeCompositorError::ManifestationInvalid)?;
        if show.show.lifecycle != ManifestationLifecycle::Prepared {
            return Err(NativeCompositorError::StaleIdentity);
        }
        self.validate_surface_binding(&show.show, &show.show.target_subject, display_base_id)?;
        self.raster_surface(
            face,
            &show.show,
            &show.show.target_subject,
            display_base_id,
            scene,
            (RasterMode::Pending, None),
        )
    }
    /// Stage an ordinary Mask with independently admitted image views. The
    /// exact Show/surface checks and scanout acknowledgement remain unchanged.
    pub fn update_pending_mask_surface_with_images(
        &mut self,
        face: &Face,
        show: &conduit_face::MaskShow,
        display_base_id: &HostBaseId,
        scene: &GraphicsScene,
        images: &dyn crate::display::ImageResolver,
    ) -> Result<&CompositionReceipt, NativeCompositorError> {
        show.validate(face)
            .map_err(|_| NativeCompositorError::ManifestationInvalid)?;
        if show.show.lifecycle != ManifestationLifecycle::Prepared {
            return Err(NativeCompositorError::StaleIdentity);
        }
        self.validate_surface_binding(&show.show, &show.show.target_subject, display_base_id)?;
        self.raster_surface(
            face,
            &show.show,
            &show.show.target_subject,
            display_base_id,
            scene,
            (RasterMode::Pending, Some(images)),
        )
    }

    /// Stage an admitted expression on this exact pending Mask occurrence.
    /// A different Plan or unchanged Face revision requires old-surface retirement.
    pub fn update_pending_configured_mask_surface(
        &mut self,
        face: &Face,
        show: &conduit_face::MaskShow,
        display_base_id: &HostBaseId,
        scene: &GraphicsScene,
        expression: &conduit_face::AdmittedVisualExpression,
    ) -> Result<&CompositionReceipt, NativeCompositorError> {
        self.update_pending_component_surface(
            face,
            show,
            display_base_id,
            scene,
            expression,
            None,
            None,
        )
    }
    pub fn update_pending_look_mask_surface(
        &mut self,
        face: &Face,
        show: &conduit_face::MaskShow,
        display: &HostBaseId,
        scene: &GraphicsScene,
        look: &conduit_face::AdmittedVisualLook,
    ) -> Result<&CompositionReceipt, NativeCompositorError> {
        if look.selected.identity().as_str() != look.visual.expression.identity.as_str()
            || !matches!(
                look.selected.visual(),
                conduit_face::LookVisualFacetOption::Some(_)
            )
        {
            return Err(NativeCompositorError::ManifestationInvalid);
        }
        self.update_pending_component_surface(
            face,
            show,
            display,
            scene,
            &look.visual,
            Some(&look.selected),
            None,
        )
    }
    /// Combine the independently admitted visual expression and image reads.
    #[allow(clippy::too_many_arguments)]
    pub fn update_pending_visual_mask_surface(
        &mut self,
        face: &Face,
        show: &conduit_face::MaskShow,
        display: &HostBaseId,
        scene: &GraphicsScene,
        expression: Option<&conduit_face::AdmittedVisualExpression>,
        images: Option<&dyn crate::display::ImageResolver>,
    ) -> Result<&CompositionReceipt, NativeCompositorError> {
        if let Some(expression) = expression {
            self.update_pending_component_surface(
                face, show, display, scene, expression, None, images,
            )
        } else if let Some(images) = images {
            self.update_pending_mask_surface_with_images(face, show, display, scene, images)
        } else {
            self.update_pending_mask_surface(face, show, display, scene)
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn update_pending_component_surface(
        &mut self,
        face: &Face,
        show: &conduit_face::MaskShow,
        display_base_id: &HostBaseId,
        scene: &GraphicsScene,
        expression: &conduit_face::AdmittedVisualExpression,
        look: Option<&conduit_face::LookInfo>,
        images: Option<&dyn crate::display::ImageResolver>,
    ) -> Result<&CompositionReceipt, NativeCompositorError> {
        if !(100..=200).contains(&expression.expression.text_scale_percent) {
            return Err(NativeCompositorError::Display(DisplayError::InvalidExtent));
        }
        show.validate(face)
            .map_err(|_| NativeCompositorError::ManifestationInvalid)?;
        if show.show.lifecycle != ManifestationLifecycle::Prepared {
            return Err(NativeCompositorError::StaleIdentity);
        }
        self.validate_surface_binding(&show.show, &show.show.target_subject, display_base_id)?;
        let surface = self
            .surfaces
            .iter_mut()
            .find(|surface| surface.surface_id == show.show.target_subject)
            .ok_or(NativeCompositorError::SurfaceNotAdmitted)?;
        if let Some(binding) = &surface.binding {
            if binding.plan_id != show.show.plan_id
                || binding.placement_id != show.show.placement_id
                || binding.front_subject != show.show.front_subject
            {
                return Err(NativeCompositorError::SurfaceAlreadyBound);
            }
            if face.revision <= binding.last_revision {
                return Err(NativeCompositorError::StaleSurfaceRevision);
            }
        }
        // Refuse unsupported metrics before replacing the retained selection.
        #[cfg(feature = "native-compositor-core")]
        super::paint::visual_look_typography(Some(expression), look)?;
        surface.visual_expression = Some(expression.clone());
        surface.visual_look = look.cloned();
        self.raster_surface(
            face,
            &show.show,
            &show.show.target_subject,
            display_base_id,
            scene,
            (RasterMode::Pending, images),
        )
    }

    /// Repaint Mask-local focus, pagination, or uncommitted input under the
    /// same acknowledged Show. The semantic Face revision must be identical;
    /// this operation cannot mint a new Show or advance application truth.
    pub fn repaint_mask_surface(
        &mut self,
        face: &Face,
        show: &conduit_face::MaskShow,
        display_base_id: &HostBaseId,
        scene: &GraphicsScene,
    ) -> Result<&CompositionReceipt, NativeCompositorError> {
        show.validate(face)
            .map_err(|_| NativeCompositorError::ManifestationInvalid)?;
        if show.show.lifecycle != ManifestationLifecycle::Available {
            return Err(NativeCompositorError::StaleIdentity);
        }
        self.validate_surface_binding(&show.show, &show.show.target_subject, display_base_id)?;
        self.raster_surface(
            face,
            &show.show,
            &show.show.target_subject,
            display_base_id,
            scene,
            (RasterMode::Repaint, None),
        )
    }
    /// Repaint local navigation under the same acknowledged Show while
    /// retaining independent, current access to every image generation.
    pub fn repaint_mask_surface_with_images(
        &mut self,
        face: &Face,
        show: &conduit_face::MaskShow,
        display_base_id: &HostBaseId,
        scene: &GraphicsScene,
        images: &dyn crate::display::ImageResolver,
    ) -> Result<&CompositionReceipt, NativeCompositorError> {
        show.validate(face)
            .map_err(|_| NativeCompositorError::ManifestationInvalid)?;
        if show.show.lifecycle != ManifestationLifecycle::Available {
            return Err(NativeCompositorError::StaleIdentity);
        }
        self.validate_surface_binding(&show.show, &show.show.target_subject, display_base_id)?;
        self.raster_surface(
            face,
            &show.show,
            &show.show.target_subject,
            display_base_id,
            scene,
            (RasterMode::Repaint, Some(images)),
        )
    }

    fn raster_surface(
        &mut self,
        face: &Face,
        manifestation: &Manifestation,
        surface_id: &str,
        display_base_id: &HostBaseId,
        scene: &GraphicsScene,
        raster: (RasterMode, Option<&dyn crate::display::ImageResolver>),
    ) -> Result<&CompositionReceipt, NativeCompositorError> {
        let (mode, images) = raster;
        // Revalidate every current read lease even when retained scene pixels
        // are reusable. An unchanged key never grants continued access.
        for command in scene.commands() {
            if let Some(key) = command.image_key() {
                images.ok_or(DisplayError::ImageUnsupported)?.resolve(key)?;
            }
        }
        self.raster_surface_with(
            face,
            manifestation,
            surface_id,
            display_base_id,
            Some(scene),
            mode,
            |buffer, previous, expression, look| {
                #[cfg(feature = "native-compositor-core")]
                let typography = super::paint::visual_look_typography(expression, look)?;
                #[cfg(feature = "native-compositor-core")]
                let display = {
                    let format = buffer.format();
                    super::raster_reuse::raster(buffer, scene, previous, |buffer, replay| {
                        if let Some(images) = images {
                            crate::display::typography::render_scene_selected_with_images(
                                buffer,
                                replay,
                                |_, command| command.text_role().into(),
                                expression.map_or(100, |value| value.expression.text_scale_percent),
                                typography,
                                |role| {
                                    super::paint::visual_look_paint(format, role, expression, look)
                                },
                                images,
                            )
                        } else {
                            crate::display::typography::render_scene_selected(
                                buffer,
                                replay,
                                |_, command| command.text_role().into(),
                                expression.map_or(100, |value| value.expression.text_scale_percent),
                                typography,
                                |role| {
                                    super::paint::visual_look_paint(format, role, expression, look)
                                },
                            )
                        }
                    })?
                };
                #[cfg(not(feature = "native-compositor-core"))]
                let display =
                    super::raster_reuse::raster(buffer, scene, previous, |buffer, replay| {
                        match images {
                            Some(images) => {
                                crate::display::render_scene_with_images(buffer, replay, images)
                            }
                            None => render_scene(buffer, replay),
                        }
                    })?;
                Ok(display)
            },
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn raster_surface_with(
        &mut self,
        face: &Face,
        manifestation: &Manifestation,
        surface_id: &str,
        display_base_id: &HostBaseId,
        scene: Option<&GraphicsScene>,
        mode: RasterMode,
        render: impl FnOnce(
            &mut SurfaceBuffer,
            Option<&GraphicsScene>,
            Option<&conduit_face::AdmittedVisualExpression>,
            Option<&conduit_face::LookInfo>,
        ) -> Result<crate::display::DisplayReceipt, NativeCompositorError>,
    ) -> Result<&CompositionReceipt, NativeCompositorError> {
        let surface = self
            .surfaces
            .iter_mut()
            .find(|surface| surface.surface_id == surface_id)
            .ok_or(NativeCompositorError::SurfaceNotAdmitted)?;
        if let Some(binding) = &surface.binding {
            if binding.plan_id != manifestation.plan_id
                || binding.placement_id != manifestation.placement_id
                || binding.front_subject != manifestation.front_subject
            {
                return Err(NativeCompositorError::SurfaceAlreadyBound);
            }
            if (mode == RasterMode::Repaint
                && (face.revision != binding.last_revision
                    || manifestation.manifestation_id != binding.manifestation_id))
                || (mode != RasterMode::Repaint && face.revision <= binding.last_revision)
            {
                return Err(NativeCompositorError::StaleSurfaceRevision);
            }
        }
        // A failed raster update must not leave the old revision routable.
        let previous = surface.raster_scene.take().filter(|_| {
            surface.receipt.as_ref().is_some_and(|receipt| {
                receipt.visual_expression == surface.visual_expression
                    && receipt.visual_look == surface.visual_look
            })
        });
        let cacheable = scene.is_some_and(super::raster_reuse::canonical);
        let previous = previous.as_ref().filter(|_| cacheable);
        surface.receipt = None;
        surface.input_ready = false;
        self.scanout_pixels = [0; MAX_COMPOSITOR_SURFACES];
        let display = render(
            &mut surface.buffer,
            previous,
            surface.visual_expression.as_ref(),
            surface.visual_look.as_ref(),
        )?;
        surface.raster_scene = scene.filter(|_| cacheable).copied();
        surface.binding = Some(SurfaceBinding {
            manifestation_id: manifestation.manifestation_id.clone(),
            plan_id: manifestation.plan_id.clone(),
            placement_id: manifestation.placement_id.clone(),
            front_subject: manifestation.front_subject.clone(),
            last_revision: face.revision,
        });
        surface.input_ready = mode == RasterMode::Available;
        surface.receipt = Some(CompositionReceipt {
            face_id: face.identity.clone(),
            manifestation_id: manifestation.manifestation_id.clone(),
            plan_id: manifestation.plan_id.clone(),
            active_play_id: manifestation.active_play_id.clone(),
            play_sequence: manifestation.play_sequence,
            placement_id: manifestation.placement_id.clone(),
            host_id: manifestation.host_id.clone(),
            boot_id: manifestation.boot_id.clone(),
            offer_generation: manifestation.offer_generation,
            presenter_implementation_id: manifestation.presenter_implementation_id.clone(),
            presenter_capability_id: manifestation.presenter_capability_id.clone(),
            presenter_artifact_id: manifestation.presenter_artifact_id.clone(),
            front_subject: manifestation.front_subject.clone(),
            display_base_id: display_base_id.clone(),
            surface_id: surface_id.into(),
            visual_expression: surface.visual_expression.clone(),
            visual_look: surface.visual_look.clone(),
            display,
        });
        if surface.visible {
            self.damage.add_layout(surface.bounds)?;
        }
        surface
            .receipt
            .as_ref()
            .ok_or(NativeCompositorError::SurfaceNotAdmitted)
    }
    fn validate_manifestation(
        &self,
        face: &Face,
        manifestation: &Manifestation,
        plan: &Plan,
        surface_id: &str,
        display_base_id: &HostBaseId,
    ) -> Result<(), NativeCompositorError> {
        self.validate_surface_binding(manifestation, surface_id, display_base_id)?;
        if manifestation.lifecycle != ManifestationLifecycle::Available {
            return Err(NativeCompositorError::StaleIdentity);
        }
        manifestation
            .validate_against(face, plan)
            .map_err(map_manifestation_error)?;
        Ok(())
    }
    fn validate_surface_binding(
        &self,
        manifestation: &Manifestation,
        surface_id: &str,
        display_base_id: &HostBaseId,
    ) -> Result<(), NativeCompositorError> {
        self.validate_surface_id(surface_id)?;
        if !self
            .admission
            .placement_ids
            .contains(&manifestation.placement_id)
        {
            return Err(NativeCompositorError::UnadmittedPlacement);
        }
        if manifestation.host_id != self.admission.host_id
            || manifestation.boot_id != self.admission.boot_id
            || manifestation.offer_generation != self.admission.offer_generation
            || manifestation.presenter_implementation_id
                != self.admission.presenter_implementation_id
            || display_base_id != &self.admission.display_base_id
            || manifestation.target_subject != surface_id
        {
            return Err(NativeCompositorError::StaleIdentity);
        }
        Ok(())
    }
}

#[cfg(all(test, feature = "native-compositor-core"))]
use super::paint::visual_paint;

#[cfg(all(test, feature = "native-compositor-core"))]
#[path = "surface_update/paint_tests.rs"]
mod paint_tests;

#[cfg(all(test, feature = "native-compositor-core"))]
#[path = "surface_update/metric_consumer_tests.rs"]
mod metric_consumer_tests;

#[cfg(all(test, feature = "native-compositor-core"))]
#[path = "surface_update/image_tests.rs"]
mod image_tests;

#[path = "surface_update/page_repaint.rs"]
mod page_repaint;
