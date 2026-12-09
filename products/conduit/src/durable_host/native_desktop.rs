//! One current joined-member desktop over the original initialized StdHost.
use crate::durable_host::{
    self,
    presentation::{
        native_desktop_memory::NativeDesktopMemory,
        native_route::{NativeRoute, Snapshot},
    },
};
use crate::durable_host_control::DurableHostRuntime;
use conduit_face::MaskShow;
use conduit_linux_display::{
    NativeInput, NativeInputObservation, NativeInputRefusal, NativeInputTime, Scanout,
};
use conduit_std_host::selected_native_mask::FundedNativeContext;
use conduitos::native_face_scene::{FaceSceneInput, NativeReadingPosition};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
#[path = "native_desktop/input.rs"]
mod input;
#[path = "native_desktop/preparation.rs"]
mod preparation;
#[path = "native_desktop/pump.rs"]
mod pump;
#[path = "native_desktop/transport.rs"]
mod transport;

struct Model {
    snapshot: Snapshot,
    shown: Option<MaskShow>,
    shapes: durable_host::presentation::native_route::ModelShapes,
}

pub(super) struct NativeDesktop {
    // External payloads keep their own original-counter guards even if the
    // foreground Host exits. They never inherit a replacement Host's counter.
    carrier: Option<FundedNativeContext<NativeRoute>>,
    model: Option<FundedNativeContext<Model>>,
    transport: FundedNativeContext<transport::Worker>,
    state: PathBuf,
    history: input::PointerHistory,
    input_sequence: u64,
    pending_input_feedback: Option<input::InputFeedback>,
    play_sequence: u64,
    admitted: bool,
    available: bool,
    input_fence: bool,
    fence_reported: bool,
    fenced_input_count: u32,
    oldest_fenced_input_ms: Option<u32>,
    next_refresh: Instant,
    reconnect: Duration,
    reading: Option<NativeReadingPosition>,
    preferred_temperature: Option<conduit_core::Unit>,
    reported_failure: Option<[u8; 32]>,
}
impl NativeDesktop {
    pub(super) fn new(state: &Path, runtime: &mut DurableHostRuntime) -> Result<Self, String> {
        let installation = durable_host::read_installation(&state.join("installation.json"))?;
        if installation.body_state.is_some() || installation.joined_body_state.is_none() {
            return Err("native desktop requires one already-admitted joined Body and no locally owned Body".into());
        }
        let contact = durable_host::membership::selected_member_contact(state)?;
        let preferred_temperature = durable_host::viewer_preferences(state)?
            .and_then(|preferences| preferences.temperature)
            .map(|temperature| match temperature {
                conduit_face::TemperatureDisplayUnit::Celsius => conduit_core::Unit::Celsius,
                conduit_face::TemperatureDisplayUnit::Fahrenheit => conduit_core::Unit::Fahrenheit,
            });
        let worker_bytes = transport::Worker::backing_bytes();
        // SAFETY: the worker owns one fixed stack and two single-slot
        // channels. Route and model payloads keep their original IMAGE guards.
        let transport = unsafe {
            runtime.presentation_host_mut()?.prepare_native_context(
                worker_bytes,
                worker_bytes,
                transport::Worker::new,
            )?
        };
        Ok(Self {
            transport,
            carrier: None,
            model: None,
            state: state.into(),
            history: input::PointerHistory::default(),
            input_sequence: 0,
            pending_input_feedback: None,
            play_sequence: 0,
            admitted: false,
            available: false,
            input_fence: true,
            fence_reported: false,
            fenced_input_count: 0,
            oldest_fenced_input_ms: None,
            next_refresh: Instant::now(),
            reconnect: Duration::from_millis(contact.reconnect_after_millis),
            reading: None,
            preferred_temperature,
            reported_failure: None,
        })
    }
    pub(super) fn progress(
        &mut self,
        runtime: &mut DurableHostRuntime,
        output: &mut Scanout<'_>,
        mut next: impl FnMut(
            &mut Scanout<'_>,
            bool,
        ) -> Result<
            (NativeInput, bool, Option<NativeInputObservation>),
            NativeInputRefusal,
        >,
    ) -> Result<(), String> {
        if let Err(error) = self.advance_transport(runtime, output) {
            self.retire_for_reconnect(runtime, output)?;
            eprintln!("native desktop exchange refused:{error:.160}");
        }
        self.release_expired_show(runtime, output)?;
        if !self.admitted && !self.transport.get().pending() && Instant::now() >= self.next_refresh
        {
            if let Err(error) = self.connect(runtime, output) {
                self.retire_for_reconnect(runtime, output)?;
                let failure = Sha256::digest(error.as_bytes()).into();
                if self.reported_failure != Some(failure) {
                    eprintln!("native desktop unavailable:{error:.160}");
                    self.reported_failure = Some(failure);
                }
            }
        }
        // Stream at most sixteen actual queue entries, including ignored SDL
        // entries. No normalized history is buffered or marked coalesced.
        struct Turn<'a, 's, F> {
            desktop: &'a mut NativeDesktop,
            runtime: &'a mut DurableHostRuntime,
            output: &'a mut Scanout<'s>,
            next: F,
        }
        let mut turn = Turn {
            desktop: self,
            runtime,
            output,
            next: &mut next,
        };
        pump::drain(
            &mut turn,
            |turn| {
                let (event, empty, observed_at) =
                    (turn.next)(turn.output, turn.desktop.input_fence)
                        .map_err(|error| format!("native input/output lifetime lost:{error:?}"))?;
                let observed_at = match observed_at {
                    Some(NativeInputObservation::Translated(time)) => Some(time),
                    Some(NativeInputObservation::Fenced(time)) => {
                        let desktop = &mut *turn.desktop;
                        desktop.fenced_input_count = desktop.fenced_input_count.saturating_add(1);
                        if let Some(age) = time.elapsed_millis() {
                            desktop.oldest_fenced_input_ms =
                                desktop.oldest_fenced_input_ms.max(Some(age));
                        }
                        None
                    }
                    None => None,
                };
                match event {
                    NativeInput::Idle => {
                        if empty {
                            if turn.desktop.input_fence {
                                // The adapter independently suppresses contacts held
                                // across the barrier until their physical release.
                                turn.desktop.history.pressed = false;
                                let count = core::mem::take(&mut turn.desktop.fenced_input_count);
                                let oldest =
                                    core::mem::take(&mut turn.desktop.oldest_fenced_input_ms);
                                if count != 0 {
                                    eprintln!("native input fence discarded={count} max_sdl_age_ms={oldest:?}");
                                }
                            }
                            turn.desktop.input_fence = false;
                            turn.desktop.fence_reported = false;
                        }
                        Ok(pump::Entry::Idle)
                    }
                    NativeInput::Pending => Ok(pump::Entry::Ignored),
                    NativeInput::Quit => Err("native output lifetime ended".into()),
                    event => Ok(pump::Entry::Occurrence((event, observed_at))),
                }
            },
            |turn, (event, observed_at)| {
                turn.desktop
                    .input(turn.runtime, turn.output, event, observed_at)
            },
        )?;
        let this = &mut *turn.desktop;
        this.flush(turn.runtime, turn.output)?;
        if this.available {
            turn.runtime
                .presentation_host_mut()?
                .with_selected_native_mask(turn.output, |session| {
                    if session.reading_settle_pending() {
                        session
                            .advance_reading_settle()
                            .map_err(|error| error.as_str().to_string())?;
                        session
                            .flush()
                            .map_err(|error| error.as_str().to_string())?;
                    }
                    Ok(())
                })?;
        }
        let settling = if this.available {
            turn.runtime
                .presentation_host_mut()?
                .with_selected_native_mask(turn.output, |session| {
                    Ok(session.reading_settle_pending())
                })?
        } else {
            false
        };
        if this.available
            && !this.history.pressed
            && !settling
            && Instant::now() >= this.next_refresh
            && this
                .carrier
                .as_ref()
                .is_some_and(|carrier| !carrier.get().renewal_due())
        {
            if let Err(error) = this.refresh(turn.runtime, turn.output) {
                this.retire_for_reconnect(turn.runtime, turn.output)?;
                eprintln!("native desktop refresh refused:{error:.160}");
            }
        }
        Ok(())
    }

    fn release_expired_show(
        &mut self,
        runtime: &mut DurableHostRuntime,
        output: &mut Scanout<'_>,
    ) -> Result<(), String> {
        if self
            .carrier
            .as_ref()
            .is_some_and(|carrier| carrier.get().check().is_err())
        {
            // Preserve scanout through replacement while fencing the expired Show.
            self.release_show(runtime, output)?;
            self.next_refresh = Instant::now() + self.reconnect;
        }
        Ok(())
    }
    fn check_current_show(
        &mut self,
        runtime: &mut DurableHostRuntime,
        output: &mut Scanout<'_>,
    ) -> Result<bool, String> {
        if !self.available {
            return Ok(false);
        }
        let carrier = self.carrier.as_ref().ok_or("native carrier absent")?;
        let shown = self
            .model
            .as_ref()
            .and_then(|model| model.get().shown.as_ref())
            .ok_or("native acknowledged Show absent")?;
        if let Err(error) = carrier.get().check_show(shown) {
            self.release_expired_show(runtime, output)?;
            if self.carrier.is_none() {
                return Ok(false);
            }
            return Err(error);
        }
        Ok(true)
    }

    fn flush(
        &mut self,
        runtime: &mut DurableHostRuntime,
        output: &mut Scanout<'_>,
    ) -> Result<(), String> {
        if !self.check_current_show(runtime, output)? {
            return Ok(());
        }
        let shown = self
            .model
            .as_ref()
            .and_then(|model| model.get().shown.as_ref())
            .ok_or("native acknowledged Show absent")?;
        runtime
            .presentation_host_mut()?
            .with_selected_native_mask(output, |session| {
                if session.show() != Some(shown) {
                    return Err("native SDK Show differs from owner acknowledgement".into());
                }
                let presented = session
                    .flush()
                    .map_err(|error| error.as_str().to_string())?;
                if let Some(feedback) = self.pending_input_feedback.take() {
                    feedback.report(presented.as_ref());
                }
                Ok(())
            })
    }
}
