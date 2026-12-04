//! Preserve the raw SDL finger window witness before enum conversion.
use sdl2::{event::Event, EventPump};
// SDL2 0.38's high-level Finger events omit raw SDL_TouchFingerEvent.windowID.
// Retain that driver witness before conversion; never infer it from coordinates.
pub(super) struct QueuedEvent {
    pub(super) event: Event,
    pub(super) touch_window: Option<u32>,
}
pub(super) fn poll_queued(_events: &mut EventPump) -> Option<QueuedEvent> {
    let mut raw = core::mem::MaybeUninit::<sdl2::sys::SDL_Event>::uninit();
    // SAFETY: the exclusive EventPump borrow keeps SDL's single event-pump
    // owner alive on its original thread. This is the same one-event poll used
    // by sdl2::EventPump; SDL initializes the union only on return value 1.
    let raw = unsafe {
        if sdl2::sys::SDL_PollEvent(raw.as_mut_ptr()) != 1 {
            return None;
        }
        raw.assume_init()
    };
    // SAFETY: only the matching SDL finger discriminants read tfinger. Other
    // union members are decoded by sdl2's existing Event::from_ll implementation.
    let touch_window = unsafe {
        match raw.type_ {
            kind if kind == sdl2::sys::SDL_EventType::SDL_FINGERDOWN as u32
                || kind == sdl2::sys::SDL_EventType::SDL_FINGERMOTION as u32
                || kind == sdl2::sys::SDL_EventType::SDL_FINGERUP as u32 =>
            {
                Some(raw.tfinger.windowID)
            }
            _ => None,
        }
    };
    Some(QueuedEvent {
        event: Event::from_ll(raw),
        touch_window,
    })
}
pub(super) fn touch_id(event: &Event) -> Option<i64> {
    match event {
        Event::FingerDown { touch_id, .. }
        | Event::FingerMotion { touch_id, .. }
        | Event::FingerUp { touch_id, .. } => Some(*touch_id),
        _ => None,
    }
}
pub(super) fn touch_window_matches(window: Option<u32>, own: u32, global: bool) -> bool {
    window == Some(own) || (window == Some(0) && global)
}

/// Allocation-free actual queue-empty witness after SDL's PollEvent sentinel.
pub(super) fn queue_empty(_events: &mut EventPump) -> bool {
    unsafe {
        sdl2::sys::SDL_HasEvents(
            sdl2::sys::SDL_EventType::SDL_FIRSTEVENT as u32,
            sdl2::sys::SDL_EventType::SDL_LASTEVENT as u32,
        ) == sdl2::sys::SDL_bool::SDL_FALSE
    }
}
