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
            if binding.compute.is_some() || binding.protected.is_some() {
                return Err(
                    "remote reservation needs owned backing for selected resource payload".into(),
                );
            }
            add(size_of::<ResourceBinding>())?;
            add(binding.pool_id.as_str().len())?;
            add(binding.class_id.as_str().len())?;
            if let Some(content) = &binding.content {
                // The reservation clones the sealed content receipt. The
                // published provider stays with its existing initialized Base.
                for text in [
                    content.contract.content_profile.as_str(),
                    content.owner_host.as_str(),
                    content.owner_boot.as_str(),
                    content.base_id.as_str(),
                    content.residence_profile.as_str(),
                ] {
                    add(text.len())?;
                }
            }
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn selected_content_receipt_funds_owned_metadata_without_copying_published_bytes() {
        let exact = conduit_signal_conformance::exact_distributed_signal_plan().unwrap();
        let advertisement = &exact.source_advertisement;
        let mut fragment = exact
            .plan
            .fragments
            .iter()
            .find(|part| part.host_id == advertisement.host_id)
            .unwrap()
            .clone();
        let ledger = KernelResourceLedger::new(advertisement).unwrap();
        let binding = ResourceBinding {
            pool_id: "pool/voice".into(),
            class_id: "conduit.resource/ryan-onnx-provider@1".into(),
            units: 1,
            protected: None,
            compute: None,
            content: None,
        };
        fragment.placements[0].resources.push(binding);
        let bare = ledger.remote_reservation_backing_bytes(&fragment).unwrap();
        let content = conduit_core::ResourceContentOffer {
            contract: conduit_core::ResourceContentRequirement {
                identity: conduit_core::ResourceSemanticIdentity::from_digest([1; 32]),
                version: conduit_core::ResourceVersionIdentity::from_digest([2; 32]),
                content_profile: "std/ryan-onnx-provider-closure@1".into(),
                maximum_bytes: 246_532_405,
                maximum_items: 1,
                retention: conduit_core::ResourceRetention::Boot,
                sharing: conduit_core::ResourceSharing::ImmutableReadMany,
                access: conduit_core::ResourceAccessMode::ReadPublished,
                generation_slots: 1,
                reader_leases: 1,
                publication_slots: 0,
                sensitive: false,
            },
            owner_host: advertisement.host_id.clone(),
            owner_boot: advertisement.boot_id.clone(),
            base_id: "base/voice".into(),
            residence_profile: "std/process-provider@1".into(),
        };
        let measured = crate::allocation_probe::begin();
        let retained = core::hint::black_box(content.clone());
        let bytes = measured.finish_bytes();
        fragment.placements[0].resources.last_mut().unwrap().content = Some(retained);
        assert_eq!(
            ledger.remote_reservation_backing_bytes(&fragment).unwrap(),
            bare + bytes
        );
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
