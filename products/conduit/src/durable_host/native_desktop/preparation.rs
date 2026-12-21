//! Staged original-counter raw/model/Scene preparation; no detached Host.
use super::*;
use crate::durable_host::presentation::native_route::NativeConnection;
use conduit_std_host::selected_native_mask::{NativeMaskPreparation, NativeMaskPresentation};
use conduitos::{native_face_mask::NativeFaceMaskError, product_bases::RetiredNativeMaskEvidence};
use std::io::Write;

enum DesktopRouteResult {
    Connected(FundedNativeContext<NativeConnection>),
    Refreshed(FundedNativeContext<NativeRoute>),
    Acknowledged(FundedNativeContext<NativeRoute>, bool),
}

pub(super) struct PendingConnection {
    worker: Option<std::thread::JoinHandle<Result<DesktopRouteResult, String>>>,
    offer: [u8; 32],
}

impl Drop for PendingConnection {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl NativeDesktop {
    fn start_route_work(
        &mut self,
        offer: [u8; 32],
        work: impl FnOnce() -> Result<DesktopRouteResult, String> + Send + 'static,
    ) -> Result<(), String> {
        if self.connection.is_some() {
            return Err("native route exchange is already pending".into());
        }
        let worker = std::thread::Builder::new()
            .name("conduit-native-route".into())
            .spawn(work)
            .map_err(|error| format!("start native route worker: {error}"))?;
        self.connection = Some(PendingConnection {
            worker: Some(worker),
            offer,
        });
        Ok(())
    }

    pub(super) fn progress_connection(
        &mut self,
        runtime: &mut DurableHostRuntime,
        output: &mut Scanout<'_>,
    ) -> Result<(), String> {
        use crate::durable_host::presentation::native_route::offer_digest;
        if let Some(pending) = self.connection.as_ref() {
            if !pending
                .worker
                .as_ref()
                .expect("retained route worker")
                .is_finished()
            {
                return Ok(());
            }
            let mut pending = self.connection.take().expect("finished route exchange");
            let result = pending
                .worker
                .take()
                .expect("finished route worker")
                .join()
                .map_err(|_| "native route worker failed")??;
            let actual = runtime.presentation_host_mut()?.advertisement();
            if pending.offer != offer_digest(actual)? {
                return Err("native route result differs from current Host advertisement".into());
            }
            return match result {
                DesktopRouteResult::Connected(carrier) => {
                    if let NativeConnection::Returned { prior, credential } = carrier.get() {
                        durable_host::membership::retain_returned_membership(
                            &self.state,
                            prior,
                            credential,
                            actual,
                        )?;
                        self.next_refresh = Instant::now();
                        return Ok(());
                    }
                    // SAFETY: selecting the already retained route adds no backing.
                    self.carrier = Some(unsafe {
                        carrier.complete(|result| match result {
                            NativeConnection::Ready(route) => Ok(route),
                            NativeConnection::Returned { .. } => {
                                Err("native connection route absent".into())
                            }
                        })
                    }?);
                    self.present(runtime, output)
                }
                DesktopRouteResult::Refreshed(carrier) => {
                    self.carrier = Some(carrier);
                    self.retire_presentation(runtime, output)?;
                    self.present(runtime, output)
                }
                DesktopRouteResult::Acknowledged(carrier, accepted) => {
                    self.carrier = Some(carrier);
                    if !accepted {
                        return Err("native owner refused stale Face; no input or replay".into());
                    }
                    let shown = self
                        .model
                        .as_ref()
                        .and_then(|model| model.get().shown.as_ref())
                        .ok_or("native Mask did not acknowledge scanout")?;
                    self.carrier
                        .as_ref()
                        .expect("acknowledged carrier")
                        .get()
                        .check_show(shown)?;
                    self.available = true;
                    self.input_fence = true;
                    self.fence_reported = false;
                    self.next_refresh = Instant::now() + Duration::from_secs(15);
                    self.reported_failure = None;
                    eprintln!("native desktop current Show acknowledged");
                    Ok(())
                }
            };
        }

        let host = runtime.presentation_host_mut()?;
        let actual = host.advertisement();
        let offer = offer_digest(actual)?;
        let bytes =
            crate::durable_host::presentation::native_carrier_policy::managed_context_bytes()?
                .checked_add(
                    crate::durable_host::presentation::native_route::connection_input_bytes(
                        &self.state,
                    )?,
                )
                .ok_or("native connection context accounting overflow")?;
        // SAFETY: the route policy covers the native carrier, with the
        // owned advertisement and path capture charged before cloning.
        let input = unsafe {
            host.prepare_native_context(bytes, bytes, || Ok((self.state.clone(), actual.clone())))
        }?;
        self.start_route_work(offer, move || {
            // SAFETY: the original allowance covers the admitted connection
            // inputs and the bounded native route result.
            unsafe { input.complete(|(state, actual)| NativeRoute::connect(&state, &actual)) }
                .map(DesktopRouteResult::Connected)
        })
    }
    pub(super) fn refresh(
        &mut self,
        runtime: &mut DurableHostRuntime,
        output: &mut Scanout<'_>,
    ) -> Result<(), String> {
        self.capture_reading(runtime, output)?;
        self.available = false;
        self.pending_input_feedback = None;
        let offer = crate::durable_host::presentation::native_route::offer_digest(
            runtime.presentation_host_mut()?.advertisement(),
        )?;
        let mut carrier = self.carrier.take().ok_or("native carrier absent")?;
        self.start_route_work(offer, move || {
            carrier.with_mut(NativeRoute::refresh)?;
            Ok(DesktopRouteResult::Refreshed(carrier))
        })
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
        let shown = model
            .get()
            .shown
            .as_ref()
            .ok_or("native Mask did not acknowledge scanout")?;
        let offer =
            crate::durable_host::presentation::native_route::offer_digest(host.advertisement())?;
        let shown = shown.clone();
        let mut carrier = self.carrier.take().ok_or("native carrier absent")?;
        self.start_route_work(offer, move || {
            let accepted = carrier.with_mut(|carrier| carrier.acknowledge(&shown))?;
            Ok(DesktopRouteResult::Acknowledged(carrier, accepted))
        })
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
