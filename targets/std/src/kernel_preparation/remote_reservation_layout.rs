//! Allocation-free ledger staging and reservation footprint for a remote fragment.
use super::*;
use core::mem::size_of;

impl KernelResourceLedger {
    /// Stage one already lowered remote reservation against the Host's original
    /// IMAGE counter. The caller retains and independently funds the runtime.
    #[allow(dead_code)] // The selected remote runtime enters here after preparation funding.
    pub(crate) fn reserve_funded_remote_fragment(
        &mut self,
        advertisement: &HostAdvertisement,
        fragment: &PlanFragment,
        lowered: &conduit_plan_lowering::lowering::LoweredPlanFragment,
        lease: &super::ImageMemoryLease,
    ) -> Result<KernelResourceReservation, String> {
        self.require_input_memory_owner(lease)?;
        let required = self.remote_reservation_backing_bytes(fragment)?;
        if required > lease.reserved_bytes()
            || lowered.identity.plan_id != fragment.plan_id
            || lowered.identity.fragment_id != fragment.fragment_id
        {
            return Err("remote reservation differs from its funded fragment backing".into());
        }
        self.preflight_image_shape([fragment])?;
        validate_exact_profile(advertisement, fragment)?;
        let mut staged = self.clone();
        let reservation =
            staged.reserve_funded_placement_resources(advertisement, fragment, lowered)?;
        for (live, admitted) in self.pools.iter_mut().zip(staged.pools) {
            live.copy_usage_from(&admitted);
        }
        for (live, admitted) in self.instances.iter_mut().zip(staged.instances) {
            live.1 = admitted.1;
        }
        Ok(reservation)
    }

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
                .clone_backing_bytes()
                .ok_or("remote reservation pool clone backing overflow")?)?;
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
            if binding.protected.is_some() {
                return Err(
                    "remote reservation needs owned backing for selected resource payload".into(),
                );
            }
            add(size_of::<ResourceBinding>())?;
            add(remote_binding_clone_bytes(binding)
                .ok_or("remote binding clone backing overflow")?)?;
        }
        Ok(bytes)
    }
}

fn remote_binding_clone_bytes(binding: &ResourceBinding) -> Option<usize> {
    let mut bytes = binding
        .pool_id
        .as_str()
        .len()
        .checked_add(binding.class_id.as_str().len())?;
    if let Some(content) = &binding.content {
        for text in [
            content.contract.content_profile.as_str(),
            content.owner_host.as_str(),
            content.owner_boot.as_str(),
            content.base_id.as_str(),
            content.residence_profile.as_str(),
        ] {
            bytes = bytes.checked_add(text.len())?;
        }
    }
    if let Some(compute) = &binding.compute {
        bytes = bytes.checked_add(compute.architecture_base_id.as_str().len())?;
        if let Some(group) = &compute.topology_group_id {
            bytes = bytes.checked_add(group.as_str().len())?;
        }
        if let Some(class) = &compute.performance_class {
            bytes = bytes.checked_add(class.as_str().len())?;
        }
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_initialized_gpu_does_not_prevent_funded_clock_or_signal_work() {
        use conduit_core::{ArchitectureBaseKind, ComputePoolContract, ComputeServiceGuarantee};
        let fixture = conduit_signal_conformance::exact_distributed_signal_plan().unwrap();
        let mut advertisement = fixture.source_advertisement;
        advertisement.resources.push(conduit_core::ResourceOffer {
            pool_id: "gpu/rehearsal".into(),
            class_id: conduit_ai::LOCAL_MODEL_COMPUTE_RESOURCE.into(),
            capacity_units: 1,
            compute: Some(ComputePoolContract {
                architecture_base_id: "gpu/device".into(),
                architecture_base_kind: ArchitectureBaseKind::HostedOs,
                service_guarantee: ComputeServiceGuarantee::Shared,
                topology_groups: vec![],
                protected_preemption: None,
            }),
            content: None,
        });
        let fragment = fixture
            .plan
            .fragments
            .iter()
            .find(|fragment| fragment.host_id == advertisement.host_id)
            .unwrap();
        let lowered = conduit_plan_lowering::lowering::lower_plan_fragment(fragment).unwrap();
        let ledger = KernelResourceLedger::new(&advertisement).unwrap();
        let footprint = ledger.remote_reservation_backing_bytes(fragment).unwrap();
        let probe = crate::allocation_probe::begin();
        let mut staged = ledger.clone();
        let reservation = staged
            .reserve_funded_placement_resources(&advertisement, fragment, &lowered)
            .unwrap();
        assert_eq!(probe.finish_bytes(), footprint);
        staged.release(reservation).unwrap();
        assert!(staged.is_idle());
    }

    #[test]
    fn selected_compute_binding_charges_all_cloned_identities() {
        use conduit_core::{ArchitectureBaseKind, ComputeReservation, ComputeServiceGuarantee};
        let binding = ResourceBinding {
            pool_id: "gpu/rehearsal".into(),
            class_id: conduit_ai::LOCAL_MODEL_COMPUTE_RESOURCE.into(),
            units: 1,
            protected: None,
            content: None,
            compute: Some(ComputeReservation {
                selected_lanes: 1,
                service_guarantee: ComputeServiceGuarantee::Shared,
                architecture_base_id: "gpu/device".into(),
                architecture_base_kind: ArchitectureBaseKind::HostedOs,
                topology_group_id: Some("gpu/topology".into()),
                performance_class: Some("class/gpu".into()),
                nominal_clock_hz: Some(1_000_000_000),
            }),
        };
        let expected = remote_binding_clone_bytes(&binding).unwrap();
        let probe = crate::allocation_probe::begin();
        let clone = binding.clone();
        assert_eq!(probe.finish_bytes(), expected);
        assert_eq!(clone, binding);
    }

    #[test]
    fn remote_reservation_funds_owned_content_identity() {
        use conduit_core::{
            ResourceAccessMode, ResourceContentOffer, ResourceContentRequirement,
            ResourceRetention, ResourceSemanticIdentity, ResourceSharing, ResourceVersionIdentity,
        };
        let fixture = conduit_signal_conformance::exact_distributed_signal_plan().unwrap();
        let ad = fixture.source_advertisement;
        let mut fragment = fixture
            .plan
            .fragments
            .into_iter()
            .find(|fragment| fragment.host_id == ad.host_id)
            .unwrap();
        let ledger = KernelResourceLedger::new(&ad).unwrap();
        let initial = ledger.remote_reservation_backing_bytes(&fragment).unwrap();
        let binding = ResourceBinding {
            pool_id: "speech/provider".into(),
            class_id: "speech/provider-slot".into(),
            units: 1,
            protected: None,
            compute: None,
            content: Some(ResourceContentOffer {
                contract: ResourceContentRequirement {
                    identity: ResourceSemanticIdentity::from_digest([1; 32]),
                    version: ResourceVersionIdentity::from_digest([2; 32]),
                    content_profile: "speech/provider-content".into(),
                    maximum_bytes: 4096,
                    maximum_items: 1,
                    retention: ResourceRetention::Boot,
                    sharing: ResourceSharing::ImmutableReadMany,
                    access: ResourceAccessMode::ReadPublished,
                    generation_slots: 1,
                    reader_leases: 1,
                    publication_slots: 0,
                    sensitive: false,
                },
                owner_host: ad.host_id.clone(),
                owner_boot: ad.boot_id.clone(),
                base_id: "speech/provider-base".into(),
                residence_profile: "speech/provider-residence".into(),
            }),
        };
        let measured = crate::allocation_probe::begin();
        let cloned = binding.clone();
        let backing = measured.finish_bytes();
        assert_eq!(cloned, binding);
        fragment.placements[0].resources.push(binding);
        assert_eq!(
            ledger.remote_reservation_backing_bytes(&fragment).unwrap(),
            initial + size_of::<ResourceBinding>() + backing
        );
    }

    #[test]
    fn selected_remote_reservation_requires_the_original_counter_and_exact_bytes() {
        let exact = conduit_signal_conformance::exact_distributed_signal_plan().unwrap();
        let advertisement = &exact.source_advertisement;
        let fragment = exact
            .plan
            .fragments
            .iter()
            .find(|f| f.host_id == advertisement.host_id)
            .unwrap();
        let lowered = conduit_plan_lowering::lowering::lower_plan_fragment(fragment).unwrap();
        let mut ledger = KernelResourceLedger::new(advertisement).unwrap();
        let mut other = KernelResourceLedger::new(advertisement).unwrap();
        let bounds = super::super::image_test_fixture::bounds();
        ledger.bind_image_bounds(&bounds).unwrap();
        other.bind_image_bounds(&bounds).unwrap();
        let bytes = ledger.remote_reservation_backing_bytes(fragment).unwrap();
        let short = ledger.fund_tick_preparation(bytes - 1).unwrap();
        assert!(ledger
            .reserve_funded_remote_fragment(advertisement, fragment, &lowered, &short)
            .is_err());
        assert!(ledger.is_idle());
        drop(short);
        let foreign = other.fund_tick_preparation(bytes).unwrap();
        assert!(ledger
            .reserve_funded_remote_fragment(advertisement, fragment, &lowered, &foreign)
            .is_err());
        assert!(ledger.is_idle());
        let exact = ledger.fund_tick_preparation(bytes).unwrap();
        let reservation = ledger
            .reserve_funded_remote_fragment(advertisement, fragment, &lowered, &exact)
            .unwrap();
        assert!(!ledger.is_idle());
        ledger.release(reservation).unwrap();
        assert!(ledger.is_idle());
    }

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
