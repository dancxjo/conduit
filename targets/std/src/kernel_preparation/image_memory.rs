//! Original selected IMAGE backing custody, independent of resource tokens.
use super::*;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

#[derive(Debug)]
pub(crate) struct BodyMemoryReceipt {
    total_bytes: usize,
}
impl BodyMemoryReceipt {
    pub(crate) fn prepared_tick(total_bytes: usize) -> Self {
        Self { total_bytes }
    }
    pub(crate) fn total_bytes(&self) -> usize {
        self.total_bytes
    }
}
#[derive(Debug, Clone)]
pub(crate) struct ImageMemoryLease {
    inner: Arc<ImageMemoryCharge>,
}
#[derive(Debug)]
struct ImageMemoryCharge {
    used: Arc<AtomicUsize>,
    bytes: AtomicUsize,
}
impl Drop for ImageMemoryCharge {
    fn drop(&mut self) {
        self.used
            .fetch_sub(self.bytes.load(Ordering::Acquire), Ordering::AcqRel);
    }
}
impl ImageMemoryLease {
    pub(crate) fn owned_backing_bytes() -> usize {
        core::mem::size_of::<ImageMemoryCharge>() + 2 * core::mem::size_of::<usize>()
    }
    /// Two independent charges belong to the same original selected IMAGE.
    /// Equal public Host or Boot labels do not establish this relationship.
    #[cfg(target_os = "linux")]
    pub(crate) fn shares_original_counter(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner.used, &other.inner.used)
    }
    pub(crate) fn same_charge(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }
    pub(crate) fn reserved_bytes(&self) -> usize {
        self.inner.bytes.load(Ordering::Acquire)
    }
    pub(crate) fn retain_result(&mut self, bytes: usize) {
        let admitted = self.reserved_bytes();
        assert!(bytes <= admitted, "result exceeds original funded backing");
        self.inner.bytes.store(bytes, Ordering::Release);
        self.inner
            .used
            .fetch_sub(admitted - bytes, Ordering::AcqRel);
    }
}
impl KernelResourceLedger {
    /// Fixed Return capture checks original ownership without allocating a
    /// diagnostic inside its framing-only reservation.
    pub(crate) fn member_return_frame_owner_is_current(&self, lease: &ImageMemoryLease) -> bool {
        self.retirement_hold.is_none()
            && self
                .image_memory
                .as_ref()
                .is_some_and(|used| Arc::ptr_eq(used, &lease.inner.used))
    }
    pub(crate) fn has_image_bounds(&self) -> bool {
        self.image_bounds.is_some()
    }
    pub(crate) fn require_input_memory_owner(
        &self,
        lease: &ImageMemoryLease,
    ) -> Result<(), String> {
        self.require_available()?;
        if self
            .image_memory
            .as_ref()
            .is_some_and(|used| Arc::ptr_eq(used, &lease.inner.used))
        {
            Ok(())
        } else {
            Err("IMAGE backing belongs to a different original counter".into())
        }
    }
    /// Temporary ledger clone and all retained reservation vectors coexist with the kernel.
    pub(crate) fn tick_reservation_backing_bytes(
        &self,
        plans: &[(&Plan, bool)],
    ) -> Result<usize, String> {
        self.reservation_backing_bytes(plans, false)
    }
    pub(crate) fn body_residence_reservation_backing_bytes(
        &self,
        plans: &[(&Plan, bool)],
    ) -> Result<usize, String> {
        self.reservation_backing_bytes(plans, true)
    }
    fn reservation_backing_bytes(
        &self,
        plans: &[(&Plan, bool)],
        body_residence: bool,
    ) -> Result<usize, String> {
        let add = |a: usize, b: usize| {
            a.checked_add(b)
                .ok_or_else(|| "IMAGE reservation backing overflow".to_string())
        };
        let mut bytes = self
            .pools
            .len()
            .checked_mul(core::mem::size_of::<PoolUsage>())
            .ok_or("IMAGE pool backing overflow")?;
        bytes = add(bytes, self.identity.0.as_str().len())?;
        bytes = add(bytes, self.identity.1.as_str().len())?;
        for pool in &self.pools {
            bytes = add(
                bytes,
                pool.hosted_clone_backing_bytes()
                    .ok_or("IMAGE Tick cannot fund the selected compute pool clone")?,
            )?;
        }
        bytes = add(
            bytes,
            self.instances
                .len()
                .checked_mul(core::mem::size_of::<(conduit_core::CapabilityId, u16)>())
                .ok_or("IMAGE capability backing overflow")?,
        )?;
        for (id, _) in &self.instances {
            bytes = add(bytes, id.0.len())?;
        }
        bytes = add(
            bytes,
            plans
                .len()
                .checked_mul(core::mem::size_of::<KernelResourceReservation>())
                .ok_or("IMAGE reservation vector overflow")?,
        )?;
        for (plan, _) in plans {
            bytes = add(bytes, plan.plan_id.0.len())?;
            bytes = add(
                bytes,
                self.instances
                    .len()
                    .checked_mul(core::mem::size_of::<(conduit_core::CapabilityId, u16)>())
                    .ok_or("IMAGE instance reservation overflow")?,
            )?;
            for (id, _) in &self.instances {
                bytes = add(bytes, id.0.len())?;
            }
            for placement in plan
                .fragments
                .iter()
                .flat_map(|fragment| &fragment.placements)
            {
                for binding in &placement.resources {
                    if binding.compute.is_some()
                        || binding.protected.is_some()
                        || (binding.content.is_some() && !body_residence)
                    {
                        return Err("IMAGE Tick resource payload is unsupported".into());
                    }
                    bytes = add(bytes, core::mem::size_of::<ResourceBinding>())?;
                    bytes = add(bytes, binding.pool_id.0.len())?;
                    bytes = add(bytes, binding.class_id.0.len())?;
                    if let Some(content) = &binding.content {
                        if binding.class_id.as_str()
                            != conduit_std_offers::JSON_SNAPSHOT_ACCESS_CLASS
                            || content.contract.content_profile.as_str() != "text/json-utf8@1"
                            || content.contract.maximum_bytes > 4096
                            || content.contract.generation_slots != 1
                            || content.contract.reader_leases != 1
                        {
                            return Err(
                                "Body reservation content has no selected JSON receipt".into()
                            );
                        }
                        for text in [
                            content.contract.content_profile.as_str(),
                            content.owner_host.as_str(),
                            content.owner_boot.as_str(),
                            content.base_id.as_str(),
                            content.residence_profile.as_str(),
                        ] {
                            bytes = add(bytes, text.len())?;
                        }
                    }
                }
            }
        }
        Ok(bytes)
    }

    fn image_heap(&self) -> Result<(&Arc<AtomicUsize>, usize), String> {
        self.require_available()?;
        let bounds = self
            .image_bounds
            .as_ref()
            .ok_or("selected IMAGE bounds missing")?;
        let limit = usize::try_from(bounds.heap_arena_bytes)
            .map_err(|_| "IMAGE heap exceeds local size")?;
        let used = self
            .image_memory
            .as_ref()
            .ok_or("original IMAGE counter missing")?;
        Ok((used, limit))
    }

    /// Check a necessary lower bound without reserving any backing.
    pub(crate) fn preflight_image_heap(&self, bytes: usize) -> Result<(), String> {
        let (used, limit) = self.image_heap()?;
        let charged = used.load(Ordering::Acquire);
        if charged.checked_add(bytes).is_none_or(|total| total > limit) {
            return Err(format!(
                "selected IMAGE has {charged} bytes charged, {bytes} bytes needed for cohort drivers, and {limit} bytes admitted"
            ));
        }
        Ok(())
    }

    /// Called only with the closed borrowed-Plan preparation footprint.
    pub(crate) fn fund_tick_preparation(&self, bytes: usize) -> Result<ImageMemoryLease, String> {
        let (used, limit) = self.image_heap()?;
        reserve_image_memory(used, limit, bytes)
    }
    pub(crate) fn reserve_funded_body(
        &mut self,
        advertisement: &HostAdvertisement,
        plans: &[(&Plan, bool)],
        receipt: &BodyMemoryReceipt,
        lease: &ImageMemoryLease,
        profile: conduit_plan_lowering::lowering::KernelStorageProfile,
    ) -> Result<Vec<KernelResourceReservation>, String> {
        self.require_input_memory_owner(lease)?;
        if receipt.total_bytes() > lease.reserved_bytes() {
            return Err("prepared Tick exceeds its admitted footprint".into());
        }
        if plans.is_empty() || plans.len() > conduit_body::MAX_BODY_PLOTS {
            return Err("funded Body partition count exceeds the admitted profile".into());
        }
        self.preflight_image_shape(plans.iter().flat_map(|(plan, _)| &plan.fragments))?;
        // A separate local candidate carries the same original counter. There
        // is no mutable admission flag that could survive a Result or unwind.
        let mut staged = self.clone();
        let mut reservations = Vec::with_capacity(plans.len());
        for (index, (plan, continuity)) in plans.iter().enumerate() {
            if *continuity || plan.fragments.len() != 1 {
                return Err("funded Tick requires one fresh local fragment".into());
            }
            let fragment = &plan.fragments[0];
            if plans[..index].iter().any(|(prior, _)| {
                prior.fragments.iter().any(|part| {
                    part.plan_id == fragment.plan_id && part.fragment_id == fragment.fragment_id
                })
            }) {
                return Err("duplicate funded Body partition".into());
            }
            let mut lowered = conduit_plan_lowering::fragment_set::lower_local_fragment_set_from_plans_with_limit(
                &[*plan], profile,
                crate::installed_std::body_kernel::funded::bounds(), lease.reserved_bytes(),
            ).map_err(|_| "funded Body resource lowering refused")?;
            let lowered = lowered
                .partitions
                .pop()
                .ok_or("funded Body resource partition missing")?;
            validate_exact_profile(advertisement, fragment)?;
            reservations.push(staged.reserve_funded_placement_resources(
                advertisement,
                fragment,
                &lowered,
            )?);
        }
        for (live, admitted) in self.pools.iter_mut().zip(staged.pools) {
            live.copy_usage_from(&admitted);
        }
        for (live, admitted) in self.instances.iter_mut().zip(staged.instances) {
            live.1 = admitted.1;
        }
        Ok(reservations)
    }
    /// Native Root has independently admitted the complete factory/Scene/Face
    /// peak. Still measure ordinary lowering and ledger clones from borrowed
    /// Plan shape before those allocations, then use the canonical final ledger.
    #[cfg(all(target_os = "linux", feature = "linux-display"))]
    pub(crate) fn reserve_funded_native_mask(
        &mut self,
        advertisement: &HostAdvertisement,
        plan: &Plan,
        factory_lease: &ImageMemoryLease,
    ) -> Result<(Vec<KernelResourceReservation>, ImageMemoryLease), String> {
        self.require_input_memory_owner(factory_lease)?;
        let profile = conduit_plan_lowering::lowering::KernelStorageProfile::new(
            conduit_plan_lowering::lowering::FIXED_KERNEL_STORAGE_PORTS_PER_NODE,
        )
        .map_err(|_| "native Mask fixed storage profile")?;
        let layout =
            conduit_plan_lowering::fragment_set::lower_local_fragment_set_layout_from_plans(
                &[plan],
                profile,
                crate::installed_std::body_kernel::funded::bounds(),
            )
            .map_err(|error| {
                format!("native Mask borrowed lowering footprint refused:{error:?}")
            })?;
        let required = layout
            .peak_owned_bytes
            .checked_add(self.tick_reservation_backing_bytes(&[(plan, false)])?)
            .and_then(|n| n.checked_add(ImageMemoryLease::owned_backing_bytes()))
            .ok_or("native Mask admission footprint overflow")?;
        // Factory-owned Plan/Face/Scene remain live: these are ADDITIONAL
        // known admission tables, never bytes borrowed from its existing lease.
        // Retain this conservative whole charge with the final reservation so
        // token vectors do not become uncharged after staged lowering retires.
        let admission_lease = self.fund_tick_preparation(required)?;
        let reservations = self.reserve_funded_body(
            advertisement,
            &[(plan, false)],
            &BodyMemoryReceipt::prepared_tick(required),
            &admission_lease,
            profile,
        )?;
        Ok((reservations, admission_lease))
    }
    #[cfg(test)]
    pub(crate) fn image_memory_observer(&self) -> Arc<AtomicUsize> {
        self.image_memory.as_ref().unwrap().clone()
    }
}

pub(super) fn reserve_image_memory(
    used: &Arc<AtomicUsize>,
    limit: usize,
    bytes: usize,
) -> Result<ImageMemoryLease, String> {
    if bytes < ImageMemoryLease::owned_backing_bytes() {
        return Err("IMAGE footprint omits lease backing".into());
    }
    used.fetch_update(Ordering::AcqRel, Ordering::Acquire, |prior| {
        prior.checked_add(bytes).filter(|next| *next <= limit)
    })
    .map_err(|prior| {
        format!(
            "selected IMAGE managed backing capacity is unavailable: {prior} charged, {bytes} requested, {limit} allowed"
        )
    })?;
    Ok(ImageMemoryLease {
        inner: Arc::new(ImageMemoryCharge {
            used: used.clone(),
            bytes: AtomicUsize::new(bytes),
        }),
    })
}
