//! Settle actual original input before issuing shared readiness.
use super::*;
impl Scanout<'_> {
    /// Before Play, discard queued input from earlier window lifetimes. Each
    /// call inspects at most the supplied allowance. Readiness requires an
    /// actual empty SDL queue, not merely the end of a poll cycle. Preparation
    /// may allocate one bounded peek slot; poll_input never performs that peek.
    pub fn prepare_input(
        &mut self,
        events: &mut EventPump,
        maximum_events: u16,
    ) -> Result<NativeInput, NativeInputRefusal> {
        self.require_live().map_err(|_| NativeInputRefusal::Lost)?;
        if maximum_events == 0 || maximum_events > 256 {
            return Err(NativeInputRefusal::InvalidBound);
        }
        if self.input_ready {
            if self
                .input_owner
                .as_ref()
                .is_some_and(|input| input.matches_display(&self.initialized))
            {
                self.check_touch_inventory()?;
                return Ok(NativeInput::Idle);
            }
            self.input_ready = false;
            self.input_owner = None;
            self.pointer.restart_preparation();
        }
        if self.input_owner.take().is_some() {
            self.pointer.restart_preparation();
        }
        let touch = TouchBinding::observe(&self.initialized, self.canvas.window())
            .map_err(|_| NativeInputRefusal::PreparationUnavailable)?;
        let queue = self
            .canvas
            .window()
            .subsystem()
            .sdl()
            .event()
            .map_err(|_| NativeInputRefusal::PreparationUnavailable)?;
        for _ in 0..maximum_events {
            let queued = poll_queued(events);
            touch
                .check(&self.initialized, self.canvas.window())
                .map_err(|_| NativeInputRefusal::PreparationUnavailable)?;
            match queued {
                Some(queued)
                    if matches!(
                        queued.event,
                        Event::FingerDown { .. }
                            | Event::FingerMotion { .. }
                            | Event::FingerUp { .. }
                    ) =>
                {
                    let global = touch_id(&queued.event).is_some_and(|id| touch.global_matches(id));
                    if touch_window_matches(
                        queued.touch_window,
                        self.initialized.window_id(),
                        global,
                    ) {
                        self.pointer.discard_touch(&queued.event);
                    }
                }
                Some(QueuedEvent {
                    event: Event::KeyDown { .. } | Event::KeyUp { .. },
                    ..
                }) => {}
                Some(QueuedEvent {
                    event:
                        event @ (Event::MouseMotion { window_id, .. }
                        | Event::MouseButtonDown { window_id, .. }
                        | Event::MouseButtonUp { window_id, .. }),
                    ..
                }) => {
                    if window_id == self.initialized.window_id() {
                        self.pointer.discard_mouse(&event);
                    }
                }
                Some(event) => {
                    if let Some(input) = self.translate_input(event)? {
                        return Ok(input);
                    }
                }
                None => {
                    let pending: Vec<Event> = queue.peek_events(1);
                    if pending.is_empty() {
                        if has_held_keys(events)? {
                            return Ok(NativeInput::Pending);
                        }
                        self.pointer
                            .reconcile_held_touch()
                            .map_err(|_| NativeInputRefusal::PreparationUnavailable)?;
                        self.pointer.prepare(events.mouse_state().left());
                        self.input_owner = Some(crate::PreparedNativeInput::prepared(
                            self.initialized.clone(),
                            touch,
                        ));
                        self.input_ready = true;
                        return Ok(NativeInput::Idle);
                    }
                }
            }
        }
        Ok(NativeInput::Pending)
    }
}
