//! Pre-Play storage for retained external Fore correlation history.
use conduit_kernel::{HostedSignLog, KernelEvent};

pub(super) fn prepare(event_items: u16, has_fore: bool) -> Result<HostedSignLog, String> {
    let event_bytes = u32::from(event_items)
        .checked_mul(
            u32::try_from(core::mem::size_of::<KernelEvent>())
                .map_err(|_| "installed Sign charge overflow")?,
        )
        .ok_or("installed Sign byte budget overflow")?;
    // Queue slots bound simultaneous payloads, not lifetime history. Every
    // remote correlation owns one retained (non-transient) kernel event, so
    // the admitted event ceiling also bounds all remote correlation entries.
    // The kernel preserves those events when transient history is evicted.
    let remote_items = if has_fore { event_items } else { 0 };
    let remote_bytes = conduit_kernel::remote_sign_storage_bytes(remote_items)
        .ok_or("external Fore remote Sign byte budget overflow")?;
    HostedSignLog::new_with_remote_storage(event_items, event_bytes, remote_items, remote_bytes)
        .map_err(|error| format!("installed Sign store: {error:?}"))
}

pub(super) fn prepare_installed(
    event_items: u16,
    lowered: &conduit_plan_lowering::lowering::LoweredPlanFragment,
    control: &crate::RunControl,
) -> Result<HostedSignLog, String> {
    let mut log = prepare(event_items, !lowered.fore_ports.is_empty())?;
    if let Some((plan, maximum)) = control.routed_budget.as_deref() {
        if plan != &lowered.identity.plan_id {
            return Err("foreign routed observation Plan".into());
        }
        let width = lowered
            .cords
            .iter()
            .filter(|cord| cord.spec.source_local().is_some())
            .map(|cord| cord.spec.maximum_value_bytes)
            .max()
            .unwrap_or(0);
        log.prepare_routed_values(width, *maximum)
            .map_err(|e| format!("installed routed Sign storage: {e:?}"))?;
    }
    Ok(log)
}
