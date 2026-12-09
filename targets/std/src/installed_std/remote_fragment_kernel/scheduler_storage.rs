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
        hosted_frame: Option<&crate::HostedFrameBack>,
    ) -> Result<Self, String> {
        let mut value_items = 0_u16;
        let mut value_bytes = 0_u32;
        let mut maximum_value_bytes = super::super::TICK_ENCODED_LEN;
        let mut sign_items = 32_u16;
        for placement in &fragment.placements {
            let budget = match hosted_frame.filter(|frame| frame.matches(placement)) {
                Some(frame) => frame.budget(),
                None => preparation::back_budget(placement)?,
            };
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
        // A queued value can coexist with a producer's current Host Call
        // and a receiver's already dispatched call. Fund Cord storage once
        // from the lowered Plan, including fragment-local Cords.
        value_items = value_items
            .checked_add(lowered.cord_value_slots)
            .ok_or("remote fragment Cord value item budget overflow")?;
        value_bytes = value_bytes
            .checked_add(lowered.cord_value_bytes)
            .ok_or("remote fragment Cord value byte budget overflow")?;
        for cord in &lowered.cords {
            maximum_value_bytes = maximum_value_bytes.max(cord.spec.byte_capacity);
        }
        let sign_items = sign_items.max(retention.event_items);
        // Local Fore correlation retains one kernel Sign per admitted transfer.
        // Reserve the same lifetime correlation bound as the ordinary Fore runner.
        let fore_sign_items = if lowered
            .fore_ports
            .iter()
            .any(|port| port.selected_line.is_none())
        {
            sign_items
        } else {
            0
        };
        Ok(Self {
            value_items: value_items.max(1),
            value_bytes: value_bytes.max(1),
            maximum_value_bytes,
            sign_items,
            remote_sign_items: remote_sign_capacity(lowered)?
                .max(retention.remote_items)
                .max(fore_sign_items),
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
    pub(crate) fn prepared_remote_sign_items(
        fragment: &PlanFragment,
        lowered: &LoweredPlanFragment,
        retention: RemoteSignRetention,
    ) -> Result<u16, String> {
        let storage = RemoteSchedulerStorage::prepare(fragment, lowered, retention, None)?;
        Ok(storage.sign_items.max(storage.remote_sign_items))
    }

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
        RemoteSchedulerStorage::prepare(fragment, lowered, retention, None)?
            .unfused_requested_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::installed_std::{InstalledBack, MAX_NODES};
    use conduit_kernel::ValueStorage;

    #[test]
    fn fragment_local_queue_does_not_borrow_its_producers_working_storage() {
        use conduit_plot::{
            check_syntax_document, expand_canonical_plot, parse_syntax_document, ProfileCatalog,
            StartupCatalog,
        };
        let mut startup = StartupCatalog::new();
        let mut profile = ProfileCatalog::new();
        conduit_time::install_time_every_catalog(&mut startup, &mut profile).unwrap();
        conduit_semantic_catalog::install_tick_face_catalog(&mut startup, &mut profile).unwrap();
        let source = include_str!("../../../../../plots/clock/main.conduit");
        let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
        let expanded = expand_canonical_plot(&checked, "clock-demo", &profile).unwrap();
        let mut host = crate::StdHost::new();
        let plan = host.plan_expanded_local(&expanded).unwrap();
        let fragment = &plan.fragments[0];
        let lowered = lower_plan_fragment(fragment).unwrap();
        assert!(lowered.remote_endpoints.is_empty());
        assert!(lowered.cord_value_slots > 0 && lowered.cord_value_bytes > 0);
        let mut values = RemoteSchedulerStorage::prepare(
            fragment,
            &lowered,
            RemoteSignRetention::default(),
            None,
        )
        .unwrap()
        .value_store()
        .unwrap();

        for cord in &lowered.cords {
            let bytes = cord.spec.byte_capacity / u32::from(cord.spec.item_capacity);
            for _ in 0..cord.spec.item_capacity {
                values.store(&vec![0; bytes as usize]).unwrap();
            }
            let remainder = cord.spec.byte_capacity % u32::from(cord.spec.item_capacity);
            assert_eq!(remainder, 0, "fixture uses equal-sized queue slots");
        }
        for placement in &fragment.placements {
            let budget = preparation::back_budget(placement).unwrap();
            let mut remaining = budget.value_bytes;
            for _ in 0..budget.value_items {
                let bytes = remaining.min(budget.maximum_value_bytes);
                values.store(&vec![0; bytes as usize]).unwrap();
                remaining -= bytes;
            }
            assert_eq!(remaining, 0);
        }
    }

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
