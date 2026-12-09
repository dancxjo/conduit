//! Staged original-counter raw/model/Scene preparation; no detached Host.
use super::*;
use conduit_std_host::selected_native_mask::{NativeMaskPreparation, NativeMaskPresentation};
use conduitos::{native_face_mask::NativeFaceMaskError, product_bases::RetiredNativeMaskEvidence};
use std::io::Write;

impl NativeDesktop {
    pub(super) fn connect(
        &mut self,
        runtime: &mut DurableHostRuntime,
        output: &mut Scanout<'_>,
    ) -> Result<(), String> {
        let host = runtime.presentation_host_mut()?;
        let actual = host.advertisement();
        let bytes =
            crate::durable_host::presentation::native_carrier_policy::managed_context_bytes()?;
        let (credential, _) = durable_host::current_joined_execution_peers(&self.state)?;
        if credential.boot_id != actual.boot_id {
            // The original native Boot path can write a returned membership.
            // Reconnect for a current Boot is read-only and uses the worker.
            let carrier = unsafe {
                host.prepare_native_context(bytes, bytes, || {
                    NativeRoute::connect(&self.state, actual)
                })
            }?;
            self.carrier = Some(carrier);
            return self.present(runtime, output);
        }
        let scope_bytes = transport::ConnectScope::BACKING_BYTES
            .checked_add(self.state.as_os_str().len())
            .ok_or("native connect scope extent overflow")?;
        // SAFETY: the offer is checked against the native 64 KiB envelope
        // before taking a single typed snapshot. The scope's backing covers
        // the captured operand and framing scratch until this exchange ends.
        let scope = unsafe {
            host.prepare_native_context(scope_bytes, scope_bytes, || {
                NativeRoute::check_connect_offer_extent(actual)?;
                Ok(transport::ConnectScope {
                    state: self.state.clone(),
                    advertisement: actual.clone(),
                })
            })?
        };
        // SAFETY: this uses the original managed carrier policy for all
        // route metadata and preparse workspaces, independently of the scope.
        let reservation = unsafe { host.prepare_native_context(bytes, bytes, || Ok(()))? };
        self.submit_transport(transport::Work::Connect(scope, reservation))
    }
    pub(super) fn refresh(
        &mut self,
        runtime: &mut DurableHostRuntime,
        output: &mut Scanout<'_>,
    ) -> Result<(), String> {
        self.capture_reading(runtime, output)?;
        self.available = false;
        self.pending_input_feedback = None;
        let carrier = self.carrier.take().ok_or("native carrier absent")?;
        self.submit_transport(transport::Work::Refresh(carrier))
    }

    fn submit_transport(&mut self, work: transport::Work) -> Result<(), String> {
        let Some(refused) = self.transport.with_mut(|worker| worker.submit(work)) else {
            return Ok(());
        };
        match refused {
            transport::Work::Connect(..) => {}
            transport::Work::Refresh(carrier) => self.carrier = Some(carrier),
            transport::Work::Acknowledge(carrier, model) => {
                self.carrier = Some(carrier);
                self.model = Some(model);
            }
        }
        Err("native presentation transport cannot accept an exchange".into())
    }

    pub(super) fn advance_transport(
        &mut self,
        runtime: &mut DurableHostRuntime,
        output: &mut Scanout<'_>,
    ) -> Result<(), String> {
        match self.transport.with_mut(transport::Worker::poll)? {
            None => Ok(()),
            Some(transport::Completion::Connected(result)) => {
                self.carrier = Some(result?);
                self.present(runtime, output)
            }
            Some(transport::Completion::Refreshed(result, carrier)) => {
                self.carrier = Some(carrier);
                result?;
                // Keep scanout stable while replacing the prior Scene and model.
                self.retire_presentation(runtime, output)?;
                self.present(runtime, output)
            }
            Some(transport::Completion::Acknowledged(result, carrier, model)) => {
                self.carrier = Some(carrier);
                self.model = Some(model);
                self.available = result?;
                if !self.available {
                    return Err("native owner refused stale Face; no input or replay".into());
                }
                self.next_refresh = Instant::now() + Duration::from_secs(15);
                self.reported_failure = None;
                eprintln!("native desktop current Show acknowledged");
                Ok(())
            }
        }
    }

    fn present(
        &mut self,
        runtime: &mut DurableHostRuntime,
        output: &mut Scanout<'_>,
    ) -> Result<(), String> {
        let carrier = self.carrier.as_ref().ok_or("native carrier absent")?;
        let shapes = carrier.get().preflight_models()?;
        let model_bytes = NativeDesktopMemory::model_bytes(shapes.face, shapes.route, shapes.plan)?
            .checked_add(FundedNativeContext::<Model>::managed_owner_bytes())
            .ok_or("native model context accounting overflow")?;
        let host = runtime.presentation_host_mut()?;
        let actual = host.advertisement();
        // SAFETY: generic preparse fences and census precede owning decode.
        let model = unsafe {
            host.prepare_native_context(model_bytes, model_bytes, || {
                carrier.get().decode_snapshot(actual).map(|snapshot| Model {
                    snapshot,
                    shown: None,
                    shapes,
                })
            })
        }?;
        let format = conduitos::display::PixelTarget::format(output);
        let width = u16::try_from(format.width).map_err(|_| "native desktop width")?;
        let height = u16::try_from(format.height).map_err(|_| "native desktop height")?;
        let snapshot = &model.get().snapshot;
        let picture_frame = host.selected_native_mask_picture_frame();
        let (peak, retained) = NativeDesktopMemory::presentation_bytes(
            &snapshot.face,
            &snapshot.route.planned_mask,
            (width, height),
            picture_frame,
            self.preferred_temperature.is_some(),
            model.get().shapes.face,
            model.get().shapes.plan,
        )?;
        let sequence = self
            .play_sequence
            .checked_add(1)
            .ok_or("native Mask play sequence exhausted")?;
        let reading = self.reading;
        // SAFETY: the managed policy covers the closed reader and the fixed
        // picture-frame variant. Pixel backing has separate admission.
        let preparation = unsafe {
            NativeMaskPreparation::root_authorized(peak, retained, |actual, _| {
                snapshot
                    .route
                    .validate_mask_host_offer(actual)
                    .map_err(|error| format!("native plan/current Host:{error:?}"))?;
                use conduitos::native_face_scene::NativeFaceScene;
                let expression = picture_frame
                    .then(conduit_face::picture_frame_expression)
                    .transpose()
                    .map_err(|error| format!("native picture-frame expression:{error:?}"))?;
                let mut scene = match &expression {
                    Some(expression) => NativeFaceScene::prepare_picture_frame(
                        snapshot.face.clone(),
                        width,
                        height,
                        snapshot.interactions_admitted,
                        expression,
                        self.preferred_temperature,
                    ),
                    None => NativeFaceScene::prepare_with_input(
                        snapshot.face.clone(),
                        width,
                        height,
                        snapshot.interactions_admitted,
                    ),
                }
                .map_err(|error| format!("native Scene:{error:?}"))?;
                if picture_frame {
                    scene.enable_touch_reading_shelf();
                }
                if let Some(reading) = reading {
                    scene.restore_reading_position(reading);
                }
                scene.set_reading_settle_enabled(true);
                Ok(NativeMaskPresentation {
                    planned: snapshot.route.planned_mask.clone(),
                    face: snapshot.face.clone(),
                    scene,
                    expression,
                    front_subject: snapshot
                        .face
                        .subjects
                        .first()
                        .ok_or("native Face has no subject")?
                        .identity
                        .clone(),
                    sequence,
                })
            })
        }?;
        host.present_selected_native_mask(preparation, output, evidence)?;
        self.play_sequence = sequence;
        self.admitted = true;
        self.available = false;
        self.pending_input_feedback = None;
        self.model = Some(model);
        let model = self.model.as_mut().ok_or("native model absent")?;
        model.with_mut(|model| {
            host.with_selected_native_mask(output, |session| {
                model.shown = session.show().cloned();
                Ok(())
            })
        })?;
        self.input_fence = true;
        self.fence_reported = false;
        let carrier = self.carrier.take().ok_or("native carrier absent")?;
        let model = self.model.take().ok_or("native model absent")?;
        self.submit_transport(transport::Work::Acknowledge(carrier, model))
    }
    fn capture_reading(
        &mut self,
        runtime: &mut DurableHostRuntime,
        output: &mut Scanout<'_>,
    ) -> Result<(), String> {
        if self.admitted {
            self.reading = runtime
                .presentation_host_mut()?
                .with_selected_native_mask(output, |session| {
                    Ok(session.scene().and_then(|scene| scene.reading_position()))
                })?;
        }
        Ok(())
    }
    pub(super) fn retire_for_reconnect(
        &mut self,
        runtime: &mut DurableHostRuntime,
        output: &mut Scanout<'_>,
    ) -> Result<(), String> {
        let wait = self
            .carrier
            .as_ref()
            .map_or(Duration::ZERO, |carrier| carrier.get().remaining());
        self.release_show(runtime, output)?;
        withdraw_pixels(output)?;
        self.next_refresh = Instant::now() + wait + self.reconnect;
        Ok(())
    }
    pub(super) fn release_show(
        &mut self,
        runtime: &mut DurableHostRuntime,
        output: &mut Scanout<'_>,
    ) -> Result<(), String> {
        self.available = false;
        self.pending_input_feedback = None;
        let _ = self.capture_reading(runtime, output);
        self.retire_presentation(runtime, output)?;
        self.carrier = None;
        self.input_fence = true;
        self.fence_reported = false;
        Ok(())
    }

    fn retire_presentation(
        &mut self,
        runtime: &mut DurableHostRuntime,
        output: &mut Scanout<'_>,
    ) -> Result<(), String> {
        if self.admitted {
            let model = self
                .model
                .as_ref()
                .ok_or("native retirement model absent")?;
            let bytes =
                NativeDesktopMemory::retirement_bytes(&model.get().snapshot.route.planned_mask)?;
            // SAFETY: this policy bounds exact admitted Sign/evidence transfer.
            unsafe {
                runtime
                    .presentation_host_mut()?
                    .retire_selected_native_mask(bytes, output, evidence)
            }?;
        }
        self.admitted = false;
        self.model = None;
        Ok(())
    }
}
fn evidence(evidence: RetiredNativeMaskEvidence) -> Result<(), NativeFaceMaskError> {
    // Compact local custody observation, not durable recording acceptance.
    let _ = writeln!(
        std::io::stderr(),
        "native Mask retired revision={} signs={} decisions={}",
        evidence.receipt.face_revision,
        evidence.receipt.kernel_signs,
        evidence.decisions
    );
    Ok(())
}

/// Root withdrawal carries no Body Face or Show claim. Reuse the already
/// initialized output; do not leave the retired Available Face on scanout.
fn withdraw_pixels(output: &mut Scanout<'_>) -> Result<(), String> {
    use conduitos::display::PixelTarget;
    let format = output.format();
    let black = [0u32; 64];
    for y in 0..format.height {
        let mut x = 0;
        while x < format.width {
            let count = (format.width - x).min(black.len() as u32) as usize;
            output
                .write_span(x, y, &black[..count])
                .map_err(|error| error.as_str().to_string())?;
            x += count as u32;
        }
    }
    output
        .commit_frame()
        .map_err(|error| error.as_str().to_string())
}
