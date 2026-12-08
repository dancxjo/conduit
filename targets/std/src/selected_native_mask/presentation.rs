//! Root-authorized finite preparation, then ordinary final-ledger admission.
use super::*;
use conduit_face::{AdmittedVisualExpression, Face, PlannedMaskPlot};
use conduitos::{
    native_compositor::CompositionReceipt, native_face_mask::NativeFaceMaskError,
    native_face_scene::NativeFaceScene, product_bases::RetiredNativeMaskEvidence,
};

/// Values materialized by the trusted owner only inside its funded factory.
/// The committed producer Face has already crossed its owner's ordinary Fore.
pub struct NativeMaskPresentation {
    pub planned: PlannedMaskPlot,
    pub face: Face,
    pub scene: NativeFaceScene,
    pub expression: Option<AdmittedVisualExpression>,
    pub front_subject: String,
    pub sequence: u64,
}
type NativeMaskFactory<'a> = dyn FnOnce(&HostAdvertisement, &BaseProviderEntry) -> Result<NativeMaskPresentation, String>
    + 'a;

pub struct NativeMaskPreparation<'a> {
    peak_bytes: usize,
    retained_bytes: usize,
    factory: Box<NativeMaskFactory<'a>>,
}
impl<'a> NativeMaskPreparation<'a> {
    /// # Safety
    /// Root independently bounds ALL factory effects, captures, exact Plan/Face
    /// ownership, verification/lowering/serialization, Scene/frame/input work,
    /// old/new overlap, evidence and Sign-log replacement. Retained bounds cover
    /// all live rendering/input backing until explicit retirement. Neither
    /// received identities nor this descriptor establish those facts. Factory
    /// must not unwind, retain side owners, perform unadmitted IO or exceed the
    /// independently reviewed peak. No default budget or authority is inferred.
    pub unsafe fn root_authorized(
        peak_bytes: usize,
        retained_bytes: usize,
        factory: impl FnOnce(&HostAdvertisement, &BaseProviderEntry) -> Result<NativeMaskPresentation, String>
            + 'a,
    ) -> Result<Self, String> {
        if retained_bytes < ImageMemoryLease::owned_backing_bytes() || peak_bytes < retained_bytes {
            return Err("native Mask preparation bounds invalid".into());
        }
        Ok(Self {
            peak_bytes,
            retained_bytes,
            factory: Box::new(factory),
        })
    }
}
impl StdHost {
    /// Prepare the current selected consumer without replacing its physical
    /// Base, input claim, original memory counter or fixed backing reservation.
    /// Current live owner/route authorization is the product owner's duty.
    pub fn present_selected_native_mask(
        &mut self,
        preparation: NativeMaskPreparation<'_>,
        output: &mut conduit_linux_display::Scanout<'_>,
        evidence_sink: impl FnOnce(RetiredNativeMaskEvidence) -> Result<(), NativeFaceMaskError>,
    ) -> Result<CompositionReceipt, String> {
        self.ready_selected_scanout()
            .ok_or("selected native scanout unavailable")?;
        let initialized = output.initialized_display()?;
        if !self
            .ready_selected_scanout()
            .is_some_and(|s| s.initialized().same_instance(&initialized))
        {
            return Err("native Mask output is not the selected initialized display".into());
        }
        let mut heap = self
            .kernel_resources
            .fund_tick_preparation(preparation.peak_bytes)?;
        let scanout = self
            .selected_scanout
            .as_mut()
            .ok_or("selected scanout absent")?;
        let mask = scanout
            .native_mask
            .as_mut()
            .ok_or("selected native Mask absent")?;
        self.kernel_resources
            .require_input_memory_owner(&mask._heap)?;
        if mask
            .input
            .as_ref()
            .is_some_and(|input| !input.prepared().matches_display(&initialized))
        {
            return Err("native Mask prepared input claim is not current".into());
        }
        if mask.failed {
            mask.owner = None;
            mask.kernel = None;
            mask.raster = None;
            if let Some(reservation) = mask.reservation.take() {
                self.kernel_resources.release(reservation)?;
            }
            mask.preparation_heap = None;
            mask.admission_heap = None;
        }
        let prepared = (preparation.factory)(&self.advertisement, &mask.entry)?;
        let prepare_image_read = mask.picture_frame
            && mask.images.is_some()
            && prepared.expression.as_ref().is_some_and(|expression| {
                expression.expression.identity == conduit_face::PICTURE_FRAME_LOOK_ID
            });
        // A new preparation always retires the previous exact Mask Play.
        mask.retire_image_read()?;
        let changed = mask
            .owner
            .as_ref()
            .is_some_and(|o| o.plan() != &prepared.planned);
        let mut evidence_sink = Some(evidence_sink);
        if changed {
            mask.failed = true;
            if let Some(owner) = mask.owner.as_mut() {
                owner
                    .retire_for_preparation(evidence_sink.take().expect("one retirement sink"))
                    .map_err(|e| e.as_str().to_string())?;
            }
            // Exact old execution is drained before its fixed arrays retire.
            mask.owner = None;
            if let Some(reservation) = mask.reservation.take() {
                self.kernel_resources.release(reservation)?;
            }
            mask.preparation_heap = None;
            mask.admission_heap = None;
        }
        let new_binding = mask.owner.is_none();
        if new_binding {
            let (mut reservations, admission_heap) = self
                .kernel_resources
                .reserve_funded_native_mask(&self.advertisement, &prepared.planned.plan, &heap)?;
            let reservation = reservations
                .pop()
                .ok_or("native Mask reservation missing")?;
            if !reservations.is_empty() {
                return Err("native Mask reservation width differs".into());
            }
            let binding = (|| -> Result<PreparedNativeMask, String> {
                let (kernel_bytes, raster_bytes) = SelectedNativeMaskBase::required_bytes(
                    initialized.width(),
                    initialized.height(),
                )?;
                let kernel = match mask.kernel.take() {
                    Some(kernel) => kernel,
                    None => UnboundNativeMaskStorage::prepare(
                        NativeMaskStorageProfile::Standard,
                        kernel_bytes,
                    )
                    .map_err(|e| format!("native Mask fixed kernel:{e:?}"))?,
                };
                let raster = match mask.raster.take() {
                    Some(raster) => raster,
                    None => PreparedCompositorBacking::prepare(
                        SURFACE,
                        u16::try_from(initialized.width()).map_err(|_| "native Mask width")?,
                        u16::try_from(initialized.height()).map_err(|_| "native Mask height")?,
                        raster_bytes,
                    )
                    .map_err(|e| format!("native Mask fixed raster:{e:?}"))?,
                };
                PreparedNativeMask::bind(
                    prepared.planned,
                    kernel,
                    raster,
                    NativeMaskStorageProfile::Standard,
                    SURFACE.into(),
                    scanout.entry.base_id.clone(),
                )
                .map_err(|error| error.as_str().to_string())
            })();
            match binding {
                Ok(owner) => {
                    mask.owner = Some(owner);
                    mask.reservation = Some(reservation);
                    mask.admission_heap = Some(admission_heap);
                }
                Err(error) => {
                    mask.failed = true;
                    self.kernel_resources.release(reservation)?;
                    return Err(error);
                }
            }
        }

        let sink = evidence_sink.take();
        let mut images = images::NativeMaskFrameImages {
            data: mask.images.as_ref(),
            read: &mut mask.image_read,
            prepare: prepare_image_read.then_some(&mask.provider),
        };
        let result = mask
            .owner
            .as_mut()
            .ok_or("native Mask owner absent")?
            .present_for_preparation(
                prepared.face,
                prepared.sequence,
                &prepared.front_subject,
                |_, _, _| Ok(prepared.scene),
                prepared.expression.as_ref(),
                &mut images,
                output,
                |evidence| match sink {
                    Some(sink) => sink(evidence),
                    None => Err(NativeFaceMaskError::Plan),
                },
            );
        match result {
            Ok(receipt) => {
                heap.retain_result(preparation.retained_bytes);
                mask.preparation_heap = Some(heap);
                mask.failed = false;
                Ok(receipt)
            }
            Err(error) => {
                mask.failed = true;
                mask.owner = None;
                let _ = mask.retire_image_read();
                if let Some(reservation) = mask.reservation.take() {
                    self.kernel_resources.release(reservation)?;
                }
                mask.preparation_heap = None;
                mask.admission_heap = None;
                Err(error.as_str().into())
            }
        }
    }
}

impl StdHost {
    /// Explicit preparation/retirement boundary for a departed owner encounter.
    /// Fixed Base accounting stays charged until a separately authorized next
    /// preparation recreates its stores or the actual Host itself retires.
    ///
    /// # Safety
    /// Root independently bounds replacement Sign-log/evidence transfer and
    /// all sink effects within `preparation_bytes`; no default is inferred.
    pub unsafe fn retire_selected_native_mask(
        &mut self,
        preparation_bytes: usize,
        output: &mut conduit_linux_display::Scanout<'_>,
        evidence_sink: impl FnOnce(RetiredNativeMaskEvidence) -> Result<(), NativeFaceMaskError>,
    ) -> Result<(), String> {
        let initialized = output.initialized_display()?;
        if !self
            .ready_selected_scanout()
            .is_some_and(|s| s.initialized().same_instance(&initialized))
        {
            return Err("native Mask retirement output is not selected initialized display".into());
        }
        let _preparation = self
            .kernel_resources
            .fund_tick_preparation(preparation_bytes)?;
        let scanout = self
            .selected_scanout
            .as_mut()
            .ok_or("selected scanout absent")?;
        let mask = scanout
            .native_mask
            .as_mut()
            .ok_or("selected native Mask absent")?;
        self.kernel_resources
            .require_input_memory_owner(&mask._heap)?;
        let result = match mask.owner.as_mut() {
            Some(owner) => owner.retire_for_preparation(evidence_sink),
            None => Ok(()),
        };
        // No Show or kernel may remain borrowable after retirement, including
        // a failed evidence handoff. Dropping cancels any incomplete Play.
        mask.failed = true;
        mask.owner = None;
        let image_retirement = mask.retire_image_read();
        mask.kernel = None;
        mask.raster = None;
        if let Some(reservation) = mask.reservation.take() {
            self.kernel_resources.release(reservation)?;
        }
        mask.preparation_heap = None;
        mask.admission_heap = None;
        result.map_err(|error| error.as_str().to_string())?;
        image_retirement
    }
}
