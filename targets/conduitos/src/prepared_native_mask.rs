//! One current Mask consumer over stores already funded by its preparation owner.
//! No producer, physical Base, memory reservation or replacement pixel store is
//! created here. The caller retains original IMAGE and input-provider custody.
use crate::{
    display::{ImageResolver, PixelTarget},
    native_compositor::{
        CompositionReceipt, CompositorAdmission, NativeCompositor, NativeCompositorError,
        PreparedCompositorBacking,
    },
    native_face_mask::NativeFaceMaskError as Error,
    native_face_scene::{FaceFrame, FaceSceneError, NativeFaceScene},
    native_mask_play::{
        CompletedNativeMaskPlay, NativeMaskInteractionSession, PreparedNativeMaskPlay,
        RetainedNativeMaskStorage, RetiredNativeMaskEvidence, UnboundNativeMaskStorage,
    },
};
use alloc::{string::String, vec};
use conduit_conduitos_mask_offer::NativeMaskStorageProfile;
use conduit_core::HostBaseId;
use conduit_face::{
    AdmittedVisualExpression, Face, FaceInteraction, MaskInteractionCorrelation, MaskShow,
    PlannedMaskPlot,
};
#[path = "prepared_native_mask/input.rs"]
mod input;
#[path = "prepared_native_mask/paint.rs"]
mod paint;

/// The preparation owner supplies independently authorized borrowed image views
/// for each generated frame. This hook grants no image read authority; every
/// image command still passes the rasterizer's resolver/lease validation.
/// The Show identifies the exact prepared Mask Play on first paint and the
/// retained acknowledged Mask Play on subsequent repaints.
pub trait PreparedNativeMaskImages {
    fn with_frame<R>(
        &mut self,
        face: &Face,
        show: &MaskShow,
        frame: &FaceFrame<'_>,
        render: impl FnOnce(Option<&dyn ImageResolver>) -> Result<R, NativeCompositorError>,
    ) -> Result<R, NativeCompositorError>;
}
pub struct NoNativeMaskImages;
impl PreparedNativeMaskImages for NoNativeMaskImages {
    fn with_frame<R>(
        &mut self,
        _: &Face,
        _: &MaskShow,
        _: &FaceFrame<'_>,
        render: impl FnOnce(Option<&dyn ImageResolver>) -> Result<R, NativeCompositorError>,
    ) -> Result<R, NativeCompositorError> {
        render(None)
    }
}

/// Affine renderer owner. The exact admitted Plan and original stores remain
/// fixed through local navigation. A different Plan requires new admission.
pub struct PreparedNativeMask {
    planned: PlannedMaskPlot,
    compositor: NativeCompositor,
    storage: Option<RetainedNativeMaskStorage>,
    session: Option<NativeMaskInteractionSession>,
    completed: Option<CompletedNativeMaskPlay>,
    scene: Option<NativeFaceScene>,
    profile: NativeMaskStorageProfile,
    surface: String,
    display_base: HostBaseId,
    geometry: (u16, u16),
    dirty: bool,
    cursor_pending: bool,
}
impl PreparedNativeMask {
    /// Caller must first admit this exact Plan against its final original
    /// ledger. Binding consumes actual fixed owners, never substitute stores.
    pub fn bind(
        planned: PlannedMaskPlot,
        kernel: UnboundNativeMaskStorage,
        raster: PreparedCompositorBacking,
        profile: NativeMaskStorageProfile,
        surface: String,
        display_base: HostBaseId,
    ) -> Result<Self, Error> {
        let storage = kernel.bind(&planned).map_err(Error::Mask)?;
        let geometry = raster.geometry();
        let fragment = planned.plan.fragments.first().ok_or(Error::Plan)?;
        let admission = CompositorAdmission::new(
            fragment.host_id.clone(),
            fragment.boot_id.clone(),
            fragment.offer_generation,
            planned.show_placement().implementation_id.clone(),
            display_base.clone(),
            vec![planned.show_placement().placement_id.clone()],
            vec![surface.clone()],
        )
        .map_err(Error::Compositor)?;
        let compositor = raster.bind(admission).map_err(Error::Compositor)?;
        Ok(Self {
            planned,
            compositor,
            storage: Some(storage),
            session: None,
            completed: None,
            scene: None,
            profile,
            surface,
            display_base,
            geometry,
            dirty: false,
            cursor_pending: false,
        })
    }
    pub fn plan(&self) -> &PlannedMaskPlot {
        &self.planned
    }
    pub fn scene(&self) -> Option<&NativeFaceScene> {
        self.scene.as_ref()
    }
    pub fn show(&self) -> Option<&MaskShow> {
        self.session
            .as_ref()
            .map(NativeMaskInteractionSession::show)
    }
    pub fn repaint_pending(&self) -> bool {
        (self.dirty || self.cursor_pending) && self.session.is_some()
    }
    pub fn reading_settle_pending(&self) -> bool {
        self.session.is_some()
            && self
                .scene
                .as_ref()
                .is_some_and(NativeFaceScene::reading_settle_pending)
    }

    /// Explicit preparation boundary, never called by input or settle. Caller
    /// admits Face/Scene/serializer and replacement Sign-log preparation work
    /// before entry. Evidence custody must transfer before the next Show starts;
    /// the sink is not a durable-recording acknowledgement.
    #[allow(clippy::too_many_arguments)]
    pub fn present_for_preparation(
        &mut self,
        face: Face,
        sequence: u64,
        front_subject: &str,
        scene_factory: impl FnOnce(Face, u16, u16) -> Result<NativeFaceScene, FaceSceneError>,
        expression: Option<&AdmittedVisualExpression>,
        images: &mut impl PreparedNativeMaskImages,
        display: &mut impl PixelTarget,
        evidence_sink: impl FnOnce(RetiredNativeMaskEvidence) -> Result<(), Error>,
    ) -> Result<CompositionReceipt, Error> {
        let result = self.present_inner(
            face,
            sequence,
            front_subject,
            scene_factory,
            expression,
            images,
            display,
            evidence_sink,
        );
        if result.is_err() {
            self.invalidate();
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn present_inner(
        &mut self,
        face: Face,
        sequence: u64,
        front: &str,
        scene_factory: impl FnOnce(Face, u16, u16) -> Result<NativeFaceScene, FaceSceneError>,
        expression: Option<&AdmittedVisualExpression>,
        images: &mut impl PreparedNativeMaskImages,
        display: &mut impl PixelTarget,
        evidence_sink: impl FnOnce(RetiredNativeMaskEvidence) -> Result<(), Error>,
    ) -> Result<CompositionReceipt, Error> {
        self.retire_for_preparation(evidence_sink)?;
        let scene =
            scene_factory(face.clone(), self.geometry.0, self.geometry.1).map_err(Error::Scene)?;
        if scene.face() != &face
            || scene.bounds().x != 0
            || scene.bounds().y != 0
            || (scene.bounds().width, scene.bounds().height) != self.geometry
        {
            return Err(Error::Face);
        }
        let pending = PreparedNativeMaskPlay::prepare_with_storage(
            &self.planned,
            &face,
            sequence,
            front,
            &self.surface,
            self.display_base.clone(),
            self.profile,
            self.storage.take().ok_or(Error::InputUnavailable)?,
        )
        .map_err(Error::Mask)?;
        let request = pending.renderer_request();
        let frame = scene.frame().map_err(Error::Scene)?;
        let receipt = images
            .with_frame(&face, request.prepared_show(), &frame, |resolver| {
                self.compositor
                    .update_pending_visual_mask_surface(
                        request.face(),
                        request.prepared_show(),
                        request.display_base_id(),
                        &frame.scene,
                        expression,
                        resolver,
                    )
                    .cloned()
            })
            .map_err(Error::Compositor)?;
        self.compositor
            .set_surface_visible(&self.surface, true)
            .map_err(Error::Compositor)?;
        self.compose(display)?;
        let acknowledgement = self
            .compositor
            .scanout_acknowledgement(&receipt, face.revision)
            .ok_or(Error::Face)?;
        let session = pending
            .complete_render(&acknowledgement)
            .map_err(Error::Mask)?;
        self.compositor
            .focus_surface(&self.surface)
            .map_err(Error::Compositor)?;
        self.compose(display)?;
        self.session = Some(session);
        self.scene = Some(scene);
        self.dirty = false;
        self.cursor_pending = false;
        Ok(receipt)
    }

    /// Explicit owner retirement before changing the selected Plan or physical
    /// consumer. Preparation owns the admitted replacement Sign-log peak.
    pub fn retire_for_preparation(
        &mut self,
        evidence_sink: impl FnOnce(RetiredNativeMaskEvidence) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let compositor = &mut self.compositor;
        let display = &self.display_base;
        let reset =
            |face: &Face, show: &MaskShow| compositor.retire_mask_binding(face, show, display);
        let retired = if let Some(session) = self.session.take() {
            Some(session.retire_retained_with(reset).map_err(Error::Mask)?)
        } else if let Some(completed) = self.completed.take() {
            Some(
                completed
                    .rearm_for_preparation_with(reset)
                    .map_err(Error::Mask)?,
            )
        } else {
            None
        };
        if let Some((storage, evidence, reset)) = retired {
            self.storage = Some(storage);
            // The old input/ack is already withdrawn after kernel drainage,
            // before transferring evidence. No copied Plan/Show is required.
            let transfer = evidence_sink(evidence);
            transfer?;
            reset.map_err(Error::Compositor)?;
        }
        self.scene = None;
        self.dirty = false;
        self.cursor_pending = false;
        Ok(())
    }

    /// Submit only after the bounded batch's pending pixels have been flushed.
    /// A stale occurrence is checked before taking the fresh pending session.
    pub fn submit(
        &mut self,
        interaction: FaceInteraction,
    ) -> Result<MaskInteractionCorrelation, Error> {
        if self.dirty || !self.keyboard_ready()? {
            return Err(Error::InputUnavailable);
        }
        self.session
            .as_ref()
            .ok_or(Error::InputUnavailable)?
            .validate_interaction(&interaction)
            .map_err(Error::Mask)?;
        let (correlation, completed) = self
            .session
            .take()
            .ok_or(Error::InputUnavailable)?
            .interact_retaining(interaction)
            .map_err(Error::Mask)?;
        self.completed = Some(completed);
        Ok(correlation)
    }
    fn invalidate(&mut self) {
        self.session.take();
        self.completed.take();
        self.scene = None;
        self.dirty = false;
        self.cursor_pending = false;
    }
}

#[cfg(test)]
#[path = "prepared_native_mask/tests.rs"]
mod tests;
