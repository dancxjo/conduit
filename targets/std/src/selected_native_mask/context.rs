//! Root-selected cooperative preparation custody on the original IMAGE counter.
use super::*;

/// Finite hosted context, distinct from a Mask Plan reservation or Show.
/// Payload is declared first so it retires before the original backing guard.
/// This owner cannot transfer its payload out or mint execution authority.
pub struct FundedNativeContext<T> {
    value: T,
    _heap: ImageMemoryLease,
}
impl<T> FundedNativeContext<T> {
    /// Inline context plus its original-counter lease allocation. Payload-owned
    /// tables, strings and temporary workspace remain separately inventoried.
    pub fn managed_owner_bytes() -> usize {
        core::mem::size_of::<Self>() + ImageMemoryLease::owned_backing_bytes()
    }

    /// Replace a staged context payload without transferring its original IMAGE
    /// lease or borrowing a second Host counter.
    ///
    /// # Safety
    /// The replacement and any overlap must fit the original reservation, and
    /// the factory may not retain backing outside the returned context.
    pub unsafe fn try_replace<U>(
        self,
        factory: impl FnOnce(T) -> Result<U, String>,
    ) -> Result<FundedNativeContext<U>, String> {
        let Self { value, _heap } = self;
        let value = factory(value)?;
        Ok(FundedNativeContext { value, _heap })
    }

    pub fn get(&self) -> &T {
        &self.value
    }
    /// Root keeps every owned result within this context's reviewed bound.
    /// Borrowing does not authorize IO, a Plan, a Show or an input route.
    pub fn with_mut<R>(&mut self, action: impl FnOnce(&mut T) -> R) -> R {
        action(&mut self.value)
    }
}
impl StdHost {
    /// Reserve hosted carrier/preparse backing on the original selected IMAGE.
    /// This is a preparation entrance, never an input-event admission shortcut.
    ///
    /// # Safety
    /// Root must independently bound all factory captures, owned managed
    /// allocations and effects before calling. Independently selected platform
    /// driver residence (SDL, OS or the cooperative Root TLS carrier) is a
    /// separate admission and must not be represented by this byte receipt. Peak covers preparation overlap and temporary
    /// storage; retained covers the context's maximum subsequent live storage,
    /// including foreground managed framing/DTO/serializer scratch. The factory and later
    /// callbacks must not retain side owners or return owned backing outside
    /// this guard. IO still requires its separately selected authority. This
    /// cooperative accounting is not allocator or hostile-code confinement.
    pub unsafe fn prepare_native_context<T>(
        &self,
        peak_bytes: usize,
        retained_bytes: usize,
        factory: impl FnOnce() -> Result<T, String>,
    ) -> Result<FundedNativeContext<T>, String> {
        if retained_bytes < ImageMemoryLease::owned_backing_bytes() || peak_bytes < retained_bytes {
            return Err("native context preparation bounds invalid".into());
        }
        self.ready_selected_scanout()
            .ok_or("native context requires the original selected display IMAGE")?;
        let mut heap = self.kernel_resources.fund_tick_preparation(peak_bytes)?;
        let value = factory()?;
        heap.retain_result(retained_bytes);
        Ok(FundedNativeContext { value, _heap: heap })
    }
}
