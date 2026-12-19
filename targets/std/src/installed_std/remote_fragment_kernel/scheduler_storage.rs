//! Shared storage dimensions for admission and remote scheduler construction.
use super::*;
use core::mem::size_of;

pub(super) struct RemoteSchedulerStorage {
    value_items: u16,
    value_bytes: u32,
    maximum_value_bytes: u32,
    sign_items: u16,
    remote_sign_items: u16,
}

impl RemoteSchedulerStorage {
    pub(super) fn prepare(
        fragment: &PlanFragment,
        lowered: &LoweredPlanFragment,
        retention: RemoteSignRetention,
    ) -> Result<Self, String> {
        let mut value_items = 0_u16;
        let mut value_bytes = 0_u32;
        let mut maximum_value_bytes = super::super::TICK_ENCODED_LEN;
        let mut sign_items = 32_u16;
        for placement in &fragment.placements {
            if super::native_clock::selected(placement) {
                for cord in fragment.connections.iter().filter(|cord| {
                    cord.source_placement_id == placement.placement_id
                        && cord.selected_line.is_none()
                }) {
                    let maximum = u64::from(cord.item_capacity)
                        * u64::from(
                            placement
                                .host_calls
                                .first()
                                .ok_or("selected clock call missing")?
                                .maximum_output_bytes,
                        );
                    value_items = value_items
                        .checked_add(cord.item_capacity)
                        .ok_or("member clock queue items overflow")?;
                    value_bytes = value_bytes
                        .checked_add(u64::from(cord.byte_capacity).min(maximum) as u32)
                        .ok_or("member clock queue bytes overflow")?;
                }
            }
            let budget = preparation::funded_remote_back_budget(placement)?;
            value_items = value_items
                .checked_add(budget.value_items)
                .ok_or("remote fragment value item budget overflow")?;
            value_bytes = value_bytes
                .checked_add(budget.value_bytes)
                .ok_or("remote fragment value byte budget overflow")?;
            sign_items = sign_items
                .checked_add(budget.sign_items)
                .ok_or("remote fragment Sign item budget overflow")?;
            maximum_value_bytes = maximum_value_bytes.max(budget.maximum_value_bytes);
        }
        for endpoint in &lowered.remote_endpoints {
            if endpoint.direction == RemoteCordDirection::Ingress {
                let cord = exact_cord(lowered, endpoint.cord)?;
                value_items = value_items
                    .checked_add(cord.item_capacity)
                    .ok_or("remote ingress value item budget overflow")?;
                value_bytes = value_bytes
                    .checked_add(cord.byte_capacity)
                    .ok_or("remote ingress value byte budget overflow")?;
                maximum_value_bytes = maximum_value_bytes.max(cord.byte_capacity);
            }
        }
        for port in &lowered.fore_ports {
            if port.direction == conduit_core::PortDirection::Input {
                value_items = value_items
                    .checked_add(port.item_capacity)
                    .ok_or("remote Fore ingress value item budget overflow")?;
                value_bytes = value_bytes
                    .checked_add(port.byte_capacity)
                    .ok_or("remote Fore ingress value byte budget overflow")?;
                maximum_value_bytes = maximum_value_bytes.max(port.byte_capacity);
            }
        }
        let remote_sign_items = remote_sign_capacity(lowered)?.max(retention.remote_items);
        Ok(Self {
            value_items: value_items.max(1),
            value_bytes: value_bytes.max(1),
            maximum_value_bytes,
            sign_items: sign_items.max(retention.event_items).max(remote_sign_items),
            remote_sign_items,
        })
    }

    pub(super) fn value_store(&self) -> Result<HostedValueStore, String> {
        HostedValueStore::new(self.value_items, self.maximum_value_bytes, self.value_bytes)
            .map_err(|error| format!("remote fragment value store: {error:?}"))
    }

    pub(super) fn sign_log(&self) -> Result<HostedSignLog, String> {
        let sign_bytes = u32::from(self.sign_items)
            .checked_mul(size_of::<conduit_kernel::KernelEvent>() as u32)
            .ok_or("remote fragment Sign byte budget overflow")?;
        let remote_bytes = conduit_kernel::remote_sign_storage_bytes(self.remote_sign_items)
            .ok_or("remote fragment remote Sign byte budget overflow")?;
        HostedSignLog::new_with_remote_storage(
            self.sign_items,
            sign_bytes,
            self.remote_sign_items,
            remote_bytes,
        )
        .map_err(|error| format!("remote fragment Sign store: {error:?}"))
    }

    fn unfused_requested_bytes(&self) -> Result<usize, String> {
        // A logical live quota can be less than the physical slot capacities.
        let value_capacity = u32::from(self.value_items)
            .checked_mul(self.maximum_value_bytes)
            .ok_or("remote fragment value storage overflow")?;
        if self.value_bytes > value_capacity {
            return Err("remote fragment live quota exceeds slot backing".into());
        }
        let values = HostedValueStore::canonical_storage_bytes(
            (0..self.value_items).map(|_| self.maximum_value_bytes),
        )
        .map_err(|_| "remote fragment value storage footprint invalid")?;
        let signs = HostedSignLog::canonical_storage_bytes(self.sign_items, self.remote_sign_items)
            .ok_or("remote fragment Sign storage footprint invalid")?;
        size_of::<KernelTables>()
            .checked_add(size_of::<InstalledScheduler>())
            .and_then(|bytes| bytes.checked_add(values))
            .and_then(|bytes| bytes.checked_add(signs))
            .ok_or_else(|| "remote fragment scheduler backing overflow".into())
    }
}

impl InstalledRemoteFragment {
    /// Requested storage for unfused scheduler preparation. This includes the
    /// transient tables while the scheduler is installed. It leaves lowering,
    /// drivers, Backs and carrier ownership to their respective admissions.
    pub fn scheduler_owned_backing_bytes(
        fragment: &PlanFragment,
        lowered: &LoweredPlanFragment,
        retention: RemoteSignRetention,
    ) -> Result<usize, String> {
        if !lowered.fusions.is_empty() {
            return Err("remote scheduler backing needs a separate fused Back layout".into());
        }
        RemoteSchedulerStorage::prepare(fragment, lowered, retention)?.unfused_requested_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::installed_std::{InstalledBack, MAX_NODES};

    #[test]
    fn exact_scheduler_storage_includes_tables_during_installation() {
        let exact = conduit_signal_conformance::exact_distributed_signal_plan().unwrap();
        for fragment in &exact.plan.fragments {
            let lowered = lower_plan_fragment(fragment).unwrap();
            let storage = RemoteSchedulerStorage {
                value_items: 4,
                value_bytes: 16,
                maximum_value_bytes: 8,
                sign_items: 32,
                remote_sign_items: remote_sign_capacity(&lowered).unwrap(),
            };
            let layout_probe = crate::allocation_probe::begin();
            let expected = storage.unfused_requested_bytes().unwrap();
            assert_eq!(layout_probe.finish_bytes(), 0);
            let preparation_probe = crate::allocation_probe::begin();
            let values = storage.value_store().unwrap();
            let signs = storage.sign_log().unwrap();
            let tables = KernelTables::prepare(&[&lowered]).unwrap();
            let scheduler = tables
                .install(
                    core::array::from_fn::<_, MAX_NODES, _>(|_| InstalledBack::Inactive),
                    values,
                    signs,
                )
                .unwrap();
            assert_eq!(preparation_probe.finish_bytes(), expected);
            drop(scheduler);
        }
    }
}
