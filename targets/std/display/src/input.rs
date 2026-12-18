//! Finite acquisition of actual SDL window input; semantic routing stays in Mask.
use crate::prepared_input::TouchBinding;
use crate::Scanout;
pub(super) mod pointer;
mod preparation;
mod queue;
use conduit_human::{KeyEvent, KeyModifiers, KeyTransition};
use conduitos::product_bases::InitializedNativeOutput;
use queue::{poll_queued, touch_id, touch_window_matches, QueuedEvent};
use sdl2::{
    event::{Event, WindowEvent},
    keyboard::{Mod, Scancode},
    EventPump,
};

#[derive(Debug, PartialEq, Eq)]
pub enum NativeInput {
    Idle,
    /// The finite inspection allowance ended; queued events remain untouched.
    Pending,
    Key(KeyEvent),
    Pointer(conduit_semantic_catalog::NormalizedPointerSample),
    Touch(conduit_semantic_catalog::NormalizedPointerSample),
    Quit,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeInputTime(u32);

impl NativeInputTime {
    /// Elapsed time on the same SDL clock that timestamped the acquired event.
    /// The 32-bit SDL tick counter wraps. Ages beyond half a cycle are ambiguous.
    pub fn elapsed_millis(self) -> Option<u32> {
        // SAFETY: SDL_GetTicks reads the shared SDL timer and has no pointer arguments.
        let now = unsafe { sdl2::sys::SDL_GetTicks() };
        let elapsed = now.wrapping_sub(self.0);
        (elapsed <= i32::MAX as u32).then_some(elapsed)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeInputObservation {
    Translated(NativeInputTime),
    Fenced(NativeInputTime),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeInputRefusal {
    Lost,
    InvalidBound,
    NotPrepared,
    PreparationUnavailable,
    InvalidKey { scancode: Option<i32> },
    InvalidPointer,
}
impl Scanout<'_> {
    /// Actual settled key-queue readiness, no interaction or resource grant.
    pub fn prepared_input(&self) -> Result<crate::PreparedNativeInput, NativeInputRefusal> {
        if !self.input_ready {
            return Err(NativeInputRefusal::NotPrepared);
        }
        self.input_owner
            .as_ref()
            .filter(|input| input.matches_display(&self.initialized))
            .cloned()
            .ok_or(NativeInputRefusal::Lost)
    }

    /// Inspect at most `maximum_events` actual queue entries without waiting.
    /// Only this live window's keys leave the driver. A key is an observation,
    /// not an action: the selected Mask must check its acknowledged Show/focus.
    /// Repeat notifications do not synthesize additional physical transitions.
    /// Focus/output loss is terminal and requires fresh output preparation.
    pub fn poll_input(
        &mut self,
        events: &mut EventPump,
        maximum_events: u16,
    ) -> Result<NativeInput, NativeInputRefusal> {
        self.require_live().map_err(|_| NativeInputRefusal::Lost)?;
        if maximum_events == 0 || maximum_events > 256 {
            return Err(NativeInputRefusal::InvalidBound);
        }
        if !self.input_ready {
            return Err(NativeInputRefusal::NotPrepared);
        }
        if !self
            .input_owner
            .as_ref()
            .is_some_and(|input| input.matches_display(&self.initialized))
        {
            return Err(NativeInputRefusal::Lost);
        }
        self.check_touch_inventory()?;
        for _ in 0..maximum_events {
            let queued = poll_queued(events);
            self.check_touch_inventory()?;
            let Some(event) = queued else {
                return Ok(NativeInput::Idle);
            };
            if let Some(input) = self.translate_input(event)? {
                return Ok(input);
            }
        }
        Ok(NativeInput::Pending)
    }
    fn translate_input(
        &mut self,
        queued: QueuedEvent,
    ) -> Result<Option<NativeInput>, NativeInputRefusal> {
        let own_window = self.initialized.window_id();
        let QueuedEvent {
            event,
            touch_window,
        } = queued;
        let global = touch_id(&event).is_some_and(|id| {
            self.input_owner
                .as_ref()
                .is_some_and(|input| input.global_touch_matches(id))
        });
        if touch_window.is_some() && !touch_window_matches(touch_window, own_window, global) {
            return Ok(None);
        }

        match event {
            Event::Quit { .. } => {
                self.lose();
                Ok(Some(NativeInput::Quit))
            }
            Event::RenderTargetsReset { .. } | Event::RenderDeviceReset { .. } => self.input_lost(),
            Event::Window {
                window_id,
                win_event,
                ..
            } if window_id == own_window => match win_event {
                WindowEvent::Close => {
                    self.lose();
                    Ok(Some(NativeInput::Quit))
                }
                WindowEvent::FocusLost
                | WindowEvent::Hidden
                | WindowEvent::Minimized
                | WindowEvent::DisplayChanged(_) => self.input_lost(),
                WindowEvent::Resized(w, h) | WindowEvent::SizeChanged(w, h)
                    if (u32::try_from(w).ok(), u32::try_from(h).ok())
                        != (
                            Some(self.initialized.window_size().0),
                            Some(self.initialized.window_size().1),
                        ) =>
                {
                    self.input_lost()
                }
                _ => Ok(None),
            },
            event @ (Event::FingerDown { .. }
            | Event::FingerMotion { .. }
            | Event::FingerUp { .. })
                if touch_window_matches(touch_window, own_window, global) =>
            {
                let (width, height) = self.initialized.window_size();
                self.pointer
                    .observe(&event, width, height)
                    .map(|sample| sample.map(NativeInput::Touch))
                    .map_err(|_| NativeInputRefusal::InvalidPointer)
            }
            event @ (Event::MouseMotion { window_id, .. }
            | Event::MouseButtonDown { window_id, .. }
            | Event::MouseButtonUp { window_id, .. })
                if window_id == own_window =>
            {
                let (width, height) = self.initialized.window_size();
                self.pointer
                    .observe(&event, width, height)
                    .map(|sample| sample.map(NativeInput::Pointer))
                    .map_err(|_| NativeInputRefusal::InvalidPointer)
            }
            Event::KeyDown {
                window_id,
                scancode,
                keymod,
                repeat: false,
                ..
            } if window_id == own_window => translate_key(scancode, keymod, KeyTransition::Pressed),
            Event::KeyUp {
                window_id,
                scancode,
                keymod,
                repeat: false,
                ..
            } if window_id == own_window => {
                translate_key(scancode, keymod, KeyTransition::Released)
            }
            _ => Ok(None),
        }
    }
    fn input_lost(&mut self) -> Result<Option<NativeInput>, NativeInputRefusal> {
        self.lose();
        Err(NativeInputRefusal::Lost)
    }
}
fn translate_key(
    scancode: Option<Scancode>,
    modifiers: Mod,
    transition: KeyTransition,
) -> Result<Option<NativeInput>, NativeInputRefusal> {
    // SDL also reports consumer usages outside the keyboard byte namespace.
    // Those occurrences have no keyboard mapping and do not end the display.
    if scancode.is_some_and(|value| u8::try_from(value as i32).is_err()) {
        return Ok(None);
    }
    key(scancode, modifiers, transition).map(Some)
}

fn key(
    scancode: Option<Scancode>,
    modifiers: Mod,
    transition: KeyTransition,
) -> Result<NativeInput, NativeInputRefusal> {
    let invalid = NativeInputRefusal::InvalidKey {
        scancode: scancode.map(|s| s as i32),
    };
    let usage = scancode
        .and_then(|s| u8::try_from(s as i32).ok())
        .ok_or(invalid)?;
    let mut bits = 0;
    for (sdl, human) in [
        (Mod::LCTRLMOD, KeyModifiers::LEFT_CONTROL),
        (Mod::LSHIFTMOD, KeyModifiers::LEFT_SHIFT),
        (Mod::LALTMOD, KeyModifiers::LEFT_ALT),
        (Mod::LGUIMOD, KeyModifiers::LEFT_GUI),
        (Mod::RCTRLMOD, KeyModifiers::RIGHT_CONTROL),
        (Mod::RSHIFTMOD, KeyModifiers::RIGHT_SHIFT),
        (Mod::RALTMOD, KeyModifiers::RIGHT_ALT),
        (Mod::RGUIMOD, KeyModifiers::RIGHT_GUI),
    ] {
        if modifiers.contains(sdl) {
            bits |= human.bits();
        }
    }
    KeyEvent::new(usage, transition, KeyModifiers::from_bits(bits))
        .map(NativeInput::Key)
        .map_err(|_| invalid)
}
#[cfg(test)]
mod tests;

fn held_key_bytes(bytes: &[u8]) -> Result<bool, NativeInputRefusal> {
    if bytes.is_empty()
        || bytes.len() > sdl2::sys::SDL_Scancode::SDL_NUM_SCANCODES as usize
        || bytes.iter().any(|value| *value > 1)
    {
        return Err(NativeInputRefusal::PreparationUnavailable);
    }
    Ok(bytes.iter().any(|value| *value != 0))
}
fn has_held_keys(_events: &EventPump) -> Result<bool, NativeInputRefusal> {
    let mut count = 0;
    // SDL owns this byte array. The live exclusive EventPump establishes the
    // initialized original-thread context; no Scancode enum conversion occurs.
    let pointer = unsafe { sdl2::sys::SDL_GetKeyboardState(&mut count) };
    if pointer.is_null()
        || count <= 0
        || count as usize > sdl2::sys::SDL_Scancode::SDL_NUM_SCANCODES as usize
    {
        return Err(NativeInputRefusal::PreparationUnavailable);
    }
    held_key_bytes(unsafe { core::slice::from_raw_parts(pointer, count as usize) })
}
impl Scanout<'_> {
    /// Observe only output lifecycle events. Keyboard/mouse/touch events stay
    /// queued for their actual admitted consumer; this grants no input authority.
    pub fn poll_output_lifecycle(
        &mut self,
        events: &mut EventPump,
        maximum_events: u16,
    ) -> Result<NativeInput, NativeInputRefusal> {
        self.require_live().map_err(|_| NativeInputRefusal::Lost)?;
        if maximum_events == 0 || maximum_events > 256 {
            return Err(NativeInputRefusal::InvalidBound);
        }
        events.pump_events();
        for _ in 0..maximum_events {
            let mut found = None;
            for (minimum, maximum) in [
                (
                    sdl2::sys::SDL_EventType::SDL_QUIT as u32,
                    sdl2::sys::SDL_EventType::SDL_QUIT as u32,
                ),
                (
                    sdl2::sys::SDL_EventType::SDL_WINDOWEVENT as u32,
                    sdl2::sys::SDL_EventType::SDL_WINDOWEVENT as u32,
                ),
                (
                    sdl2::sys::SDL_EventType::SDL_RENDER_TARGETS_RESET as u32,
                    sdl2::sys::SDL_EventType::SDL_RENDER_DEVICE_RESET as u32,
                ),
            ] {
                let mut event = core::mem::MaybeUninit::<sdl2::sys::SDL_Event>::uninit();
                // SDL fills one matching initialized union. GETEVENT removes only
                // these lifecycle types and never consumes unrelated input.
                let count = unsafe {
                    sdl2::sys::SDL_PeepEvents(
                        event.as_mut_ptr(),
                        1,
                        sdl2::sys::SDL_eventaction::SDL_GETEVENT,
                        minimum,
                        maximum,
                    )
                };
                if count < 0 {
                    return Err(NativeInputRefusal::PreparationUnavailable);
                }
                if count == 1 {
                    found = Some(unsafe { Event::from_ll(event.assume_init()) });
                    break;
                }
            }
            let Some(event) = found else {
                return Ok(NativeInput::Idle);
            };
            if let Some(input) = self.translate_input(QueuedEvent {
                event,
                touch_window: None,
            })? {
                return Ok(input);
            }
        }
        Ok(NativeInput::Pending)
    }
}

impl Scanout<'_> {
    fn check_touch_inventory(&mut self) -> Result<(), NativeInputRefusal> {
        if self
            .input_owner
            .as_ref()
            .is_none_or(|input| input.check_touch(self.canvas.window()).is_err())
        {
            if let Some(input) = self.input_owner.as_ref() {
                input.revoke();
            }
            self.input_ready = false;
            return Err(NativeInputRefusal::Lost);
        }
        Ok(())
    }
    /// Inspect exactly zero or one raw entries, including ignored events. Idle
    /// means no translated occurrence, while the second result is an actual
    /// queue-empty witness; SDL's poll sentinel alone cannot release a fence.
    /// Fenced history is discarded and held pointers stay unarmed until Up.
    pub fn poll_input_entry(
        &mut self,
        events: &mut EventPump,
        fenced: bool,
    ) -> Result<(NativeInput, bool, Option<NativeInputObservation>), NativeInputRefusal> {
        self.require_live().map_err(|_| NativeInputRefusal::Lost)?;
        if !self.input_ready {
            return Err(NativeInputRefusal::NotPrepared);
        }
        if !self
            .input_owner
            .as_ref()
            .is_some_and(|input| input.matches_display(&self.initialized))
        {
            return Err(NativeInputRefusal::Lost);
        }
        self.check_touch_inventory()?;
        let queued = poll_queued(events);
        self.check_touch_inventory()?;
        let Some(queued) = queued else {
            let empty = queue::queue_empty(events);
            if fenced && empty {
                if has_held_keys(events)? {
                    return Ok((NativeInput::Pending, false, None));
                }
                self.pointer
                    .reconcile_held_touch()
                    .map_err(|_| NativeInputRefusal::PreparationUnavailable)?;
                self.pointer.prepare(events.mouse_state().left());
            }
            return Ok((
                if empty {
                    NativeInput::Idle
                } else {
                    NativeInput::Pending
                },
                empty,
                None,
            ));
        };
        let observed_at = NativeInputTime(queued.event.get_timestamp());
        if fenced {
            let observation = Some(NativeInputObservation::Fenced(observed_at));
            match &queued.event {
                Event::FingerDown { .. } | Event::FingerMotion { .. } | Event::FingerUp { .. } => {
                    let global = touch_id(&queued.event).is_some_and(|id| {
                        self.input_owner
                            .as_ref()
                            .is_some_and(|input| input.global_touch_matches(id))
                    });
                    if touch_window_matches(
                        queued.touch_window,
                        self.initialized.window_id(),
                        global,
                    ) {
                        self.pointer.discard_touch(&queued.event);
                        return Ok((NativeInput::Pending, false, observation));
                    }
                    return Ok((NativeInput::Pending, false, None));
                }
                Event::KeyDown { window_id, .. } | Event::KeyUp { window_id, .. } => {
                    let observation =
                        observation.filter(|_| *window_id == self.initialized.window_id());
                    return Ok((NativeInput::Pending, false, observation));
                }
                event @ (Event::MouseMotion { window_id, .. }
                | Event::MouseButtonDown { window_id, .. }
                | Event::MouseButtonUp { window_id, .. }) => {
                    if *window_id == self.initialized.window_id() {
                        self.pointer.discard_mouse(event);
                        return Ok((NativeInput::Pending, false, observation));
                    }
                    return Ok((NativeInput::Pending, false, None));
                }
                _ => {}
            }
        }
        let input = self
            .translate_input(queued)?
            .unwrap_or(NativeInput::Pending);
        let observed_at = matches!(
            input,
            NativeInput::Key(_) | NativeInput::Pointer(_) | NativeInput::Touch(_)
        )
        .then_some(NativeInputObservation::Translated(observed_at));
        Ok((input, false, observed_at))
    }
}
#[cfg(test)]
#[path = "input/touch_tests.rs"]
mod touch_tests;
