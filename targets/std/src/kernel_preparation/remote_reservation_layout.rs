//! Allocation-free ledger staging and reservation footprint for a remote fragment.
use super::*;
use core::mem::size_of;

impl KernelResourceLedger {
    /// Count the staging clone and the exact requested reservation backing.
    /// Preparation still needs separate lowering, driver and Line custody.
    #[allow(dead_code)] // The selected remote IMAGE funding path is being assembled.
    pub(crate) fn remote_reservation_backing_bytes(
        &self,
        fragment: &PlanFragment,
    ) -> Result<usize, String> {
        self.require_available()?;
        let mut bytes = 0usize;
        let mut add = |size: usize| {
            bytes = bytes
                .checked_add(size)
                .ok_or("remote reservation backing overflow")?;
            Ok::<_, &str>(())
        };
        add(self.identity.0.as_str().len())?;
        add(self.identity.1.as_str().len())?;
        add(self
            .pools
            .len()
            .checked_mul(size_of::<PoolUsage>())
            .ok_or("remote reservation pools overflow")?)?;
        for pool in &self.pools {
            add(pool
                .tick_clone_backing_bytes()
                .ok_or("remote reservation compute pools unsupported")?)?;
        }
        let instances = self
            .instances
            .len()
            .checked_mul(size_of::<(conduit_core::CapabilityId, u16)>())
            .ok_or("remote reservation instances overflow")?;
        add(instances)?;
        add(instances)?;
        for (id, _) in &self.instances {
            add(id.as_str().len())?;
            if fragment
                .placements
                .iter()
                .any(|placement| &placement.capability_id == id)
            {
                add(id.as_str().len())?;
            }
        }
        add(fragment.plan_id.as_str().len())?;
        for binding in fragment
            .placements
            .iter()
            .flat_map(|placement| &placement.resources)
        {
            if binding.compute.is_some() || binding.protected.is_some() || binding.content.is_some()
            {
                return Err(
                    "remote reservation needs owned backing for selected resource payload".into(),
                );
            }
            add(size_of::<ResourceBinding>())?;
            add(binding.pool_id.as_str().len())?;
            add(binding.class_id.as_str().len())?;
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_remote_reservation_shape_matches_staged_allocation() {
        let exact = conduit_signal_conformance::exact_distributed_signal_plan().unwrap();
        for advertisement in [&exact.source_advertisement, &exact.sink_advertisement] {
            let fragment = exact
                .plan
                .fragments
                .iter()
                .find(|f| f.host_id == advertisement.host_id)
                .unwrap();
            let ledger = KernelResourceLedger::new(advertisement).unwrap();
            let lowered = conduit_plan_lowering::lowering::lower_plan_fragment(fragment).unwrap();
            let layout_probe = crate::allocation_probe::begin();
            let expected = ledger.remote_reservation_backing_bytes(fragment).unwrap();
            assert_eq!(layout_probe.finish_bytes(), 0);
            let measured = crate::allocation_probe::begin();
            let mut staged = ledger.clone();
            let reservation = staged
                .reserve_funded_placement_resources(advertisement, fragment, &lowered)
                .unwrap();
            assert_eq!(measured.finish_bytes(), expected);
            staged.release(reservation).unwrap();
            assert!(staged.is_idle());
        }
    }
}
