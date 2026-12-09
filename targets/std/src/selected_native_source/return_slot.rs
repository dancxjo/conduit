//! The original native provider comes back only after the retained route drops.
use super::{InitializedNativeSource, NativeProvider};
use std::{
    borrow::{Borrow, BorrowMut},
    sync::{Arc, Mutex},
};

#[allow(dead_code)]
pub(crate) struct NativeSourceReturnSlot {
    returned: Arc<Mutex<Option<InitializedNativeSource>>>,
}

#[allow(dead_code)]
impl NativeSourceReturnSlot {
    pub(crate) const BACKING_BYTES: usize = core::mem::size_of::<
        Mutex<Option<InitializedNativeSource>>,
    >() + 2 * core::mem::size_of::<usize>();

    pub(crate) fn new() -> Self {
        Self {
            returned: Arc::new(Mutex::new(None)),
        }
    }

    /// Reserve the one return slot before taking the original provider. A
    /// second operation cannot enter while the first holds this slot, even
    /// when its provider has not yet returned.
    pub(crate) fn require_available(&self) -> Result<(), String> {
        if self.in_use() || self.has_returned() {
            return Err("native Source return slot already has custody".into());
        }
        Ok(())
    }

    pub(crate) fn in_use(&self) -> bool {
        Arc::strong_count(&self.returned) != 1
    }

    pub(crate) fn has_returned(&self) -> bool {
        self.returned.lock().unwrap().is_some()
    }

    pub(crate) fn take_returned(&mut self) -> Option<InitializedNativeSource> {
        self.returned.lock().unwrap().take()
    }

    pub(crate) fn retain(&self, owner: InitializedNativeSource) -> ReturningNativeSource {
        ReturningNativeSource {
            owner: Some(owner),
            returned: Arc::clone(&self.returned),
        }
    }
}

pub(crate) struct ReturningNativeSource {
    owner: Option<InitializedNativeSource>,
    returned: Arc<Mutex<Option<InitializedNativeSource>>>,
}

impl Borrow<NativeProvider> for ReturningNativeSource {
    fn borrow(&self) -> &NativeProvider {
        self.owner.as_ref().expect("retained native owner").borrow()
    }
}

impl BorrowMut<NativeProvider> for ReturningNativeSource {
    fn borrow_mut(&mut self) -> &mut NativeProvider {
        self.owner
            .as_mut()
            .expect("retained native owner")
            .borrow_mut()
    }
}

impl Drop for ReturningNativeSource {
    fn drop(&mut self) {
        // NativeSourceOperation drains before dropping its provider. The lock
        // protects transfer only; reading and polling never take this lock.
        let mut slot = self.returned.lock().unwrap();
        assert!(slot.is_none(), "native Source returned twice");
        *slot = self.owner.take();
    }
}
