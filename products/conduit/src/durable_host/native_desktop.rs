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
use conduit_linux_display::{NativeInput, NativeInputRefusal, Scanout};
use conduit_std_host::selected_native_mask::FundedNativeContext;
use conduitos::native_face_scene::{FaceSceneInput, NativeReadingPosition};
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
    state: PathBuf,
    history: input::PointerHistory,
    input_sequence: u64,
    play_sequence: u64,
    admitted: bool,
    available: bool,
    input_fence: bool,
    fence_reported: bool,
    next_refresh: Instant,
    reconnect: Duration,
    reading: Option<NativeReadingPosition>,
    reported_failure: bool,
}
impl NativeDesktop {
    pub(super) fn new(state: &Path) -> Result<Self, String> {
        let installation = durable_host::read_installation(&state.join("installation.json"))?;
        if installation.body_state.is_some() || installation.joined_body_state.is_none() {
            return Err("native desktop requires one already-admitted joined Body and no locally owned Body".into());
        }
        let contact = durable_host::membership::selected_member_contact(state)?;
        Ok(Self {
            carrier: None,
            model: None,
            state: state.into(),
            history: input::PointerHistory::default(),
            input_sequence: 0,
            play_sequence: 0,
            admitted: false,
            available: false,
            input_fence: true,
            fence_reported: false,
            next_refresh: Instant::now(),
            reconnect: Duration::from_millis(contact.reconnect_after_millis),
            reading: None,
            reported_failure: false,
        })
    }
    pub(super) fn progress(
        &mut self,
        runtime: &mut DurableHostRuntime,
        output: &mut Scanout<'_>,
        mut next: impl FnMut(&mut Scanout<'_>, bool) -> Result<(NativeInput, bool), NativeInputRefusal>,
    ) -> Result<(), String> {
        if let Some(carrier) = self.carrier.as_ref() {
            if carrier.get().check().is_err() || carrier.get().renewal_due() {
                let wait = carrier.get().remaining();
                self.retire(runtime, output)?;
                // The current finite owner return server owns its listener
                // until this grant ends. Do not overlap a replacement Resume.
                self.next_refresh = Instant::now() + wait + self.reconnect;
            }
        }
        if !self.admitted && Instant::now() >= self.next_refresh {
            if let Err(error) = self.connect(runtime, output) {
                self.retire_for_reconnect(runtime, output)?;
                if !self.reported_failure {
                    eprintln!("native desktop unavailable:{error:.160}");
                    self.reported_failure = true;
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
                let (event, empty) = (turn.next)(turn.output, turn.desktop.input_fence)
                    .map_err(|error| format!("native input/output lifetime lost:{error:?}"))?;
                match event {
                    NativeInput::Idle => {
                        if empty {
                            if turn.desktop.input_fence {
                                // The adapter independently suppresses contacts held
                                // across the barrier until their physical release.
                                turn.desktop.history.pressed = false;
                            }
                            turn.desktop.input_fence = false;
                            turn.desktop.fence_reported = false;
                        }
                        Ok(pump::Entry::Idle)
                    }
                    NativeInput::Pending => Ok(pump::Entry::Ignored),
                    NativeInput::Quit => Err("native output lifetime ended".into()),
                    event => Ok(pump::Entry::Occurrence(event)),
                }
            },
            |turn, event| turn.desktop.input(turn.runtime, turn.output, event),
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
        {
            if let Err(error) = this.refresh(turn.runtime, turn.output) {
                this.retire_for_reconnect(turn.runtime, turn.output)?;
                eprintln!("native desktop refresh refused:{error:.160}");
            }
        }
        Ok(())
    }
    fn flush(
        &mut self,
        runtime: &mut DurableHostRuntime,
        output: &mut Scanout<'_>,
    ) -> Result<(), String> {
        if !self.available {
            return Ok(());
        }
        let carrier = self.carrier.as_ref().ok_or("native carrier absent")?;
        let shown = self
            .model
            .as_ref()
            .and_then(|model| model.get().shown.as_ref())
            .ok_or("native acknowledged Show absent")?;
        carrier.get().check_show(shown)?;
        runtime
            .presentation_host_mut()?
            .with_selected_native_mask(output, |session| {
                if session.show() != Some(shown) {
                    return Err("native SDK Show differs from owner acknowledgement".into());
                }
                session
                    .flush()
                    .map(|_| ())
                    .map_err(|error| error.as_str().into())
            })
    }
}
