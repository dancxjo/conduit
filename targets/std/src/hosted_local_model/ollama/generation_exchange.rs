//! One reusable request/result slot shared with the provider worker.
use super::generation_worker::Slot;
#[cfg(target_os = "linux")]
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

#[derive(Default)]
struct State {
    request: Option<Slot>,
    result: Option<Slot>,
    closed: bool,
    exited: bool,
}

#[derive(Default)]
pub(super) struct Exchange {
    state: Mutex<State>,
    ready: Condvar,
}

impl Exchange {
    #[cfg(target_os = "linux")]
    pub(super) fn backing_bytes() -> usize {
        std::alloc::Layout::new::<[AtomicUsize; 2]>()
            .extend(std::alloc::Layout::new::<Self>())
            .expect("fixed generation exchange layout")
            .0
            .pad_to_align()
            .size()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub(super) fn submit(&self, slot: Slot) -> Result<(), Slot> {
        let mut state = self.state();
        if state.closed || state.exited || state.request.is_some() || state.result.is_some() {
            return Err(slot);
        }
        state.request = Some(slot);
        self.ready.notify_one();
        Ok(())
    }

    pub(super) fn receive(&self) -> Option<Slot> {
        let mut state = self.state();
        loop {
            // Drain the submitted slot on close so retirement can preserve
            // the final provider sequence, as on the ordinary request path.
            if let Some(slot) = state.request.take() {
                return Some(slot);
            }
            if state.closed {
                return None;
            }
            state = self
                .ready
                .wait(state)
                .unwrap_or_else(|error| error.into_inner());
        }
    }

    pub(super) fn publish(&self, slot: Slot) {
        let mut state = self.state();
        debug_assert!(state.result.is_none());
        state.result = Some(slot);
    }

    pub(super) fn poll(&self) -> Result<Option<Slot>, ()> {
        let mut state = self.state();
        if state.result.is_none() && state.exited {
            return Err(());
        }
        Ok(state.result.take())
    }

    pub(super) fn close(&self) {
        self.state().closed = true;
        self.ready.notify_one();
    }
}

pub(super) struct WorkerExit(pub(super) Arc<Exchange>);

impl Drop for WorkerExit {
    fn drop(&mut self) {
        self.0.state().exited = true;
    }
}
