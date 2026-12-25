//! One independently verified immutable receipt for a closed ordinary numeric
//! Plan. No reservations, effects or live Back state can survive a Play here.
//! Separate Host-owned retained preparation backing (not a Play reservation):
//! one exact-sized immutable receipt of at most NUMERICAL_RESULT_MAX_BYTES (8192),
//! six independently bounded identity strings (128 bytes each), fixed scope and
//! Arc metadata. No certificate scratch, Plan clone, or resource grant is held.
//! Each fresh Back's own output storage remains covered by its ordinary budget.
use super::{back::InstalledBack, factory::BackBudget, numerical_back};
use conduit_core::*;
use conduit_semantic_catalog::{
    FrozenNumericalReceipt, NUMERICAL_FACE_KIND, NUMERICAL_REALIZE_KIND,
};

pub(crate) struct ClosedNumericalScope {
    plan: PlanId,
    fragment: FragmentId,
    host: HostId,
    boot: BootId,
    generation: OfferGeneration,
    protocol: u16,
    profile: HostProfileId,
    placement: PlacementId,
    receipt: FrozenNumericalReceipt,
}
impl ClosedNumericalScope {
    /// Only one producer and direct numerical-result Faces, no input, remote,
    /// fused/dynamic machinery, or unsupported other local kinds. Other paths
    /// retain existing independent numerical validation and preparation.
    pub(crate) fn eligible(fragment: &PlanFragment) -> bool {
        fragment.placements.len() >= 2
            && fragment.placements.len() <= 33
            && fragment
                .placements
                .iter()
                .filter(|g| g.kind_id.as_str() == NUMERICAL_REALIZE_KIND)
                .count()
                == 1
            && fragment.placements.iter().all(|g| {
                matches!(
                    g.kind_id.as_str(),
                    NUMERICAL_REALIZE_KIND | NUMERICAL_FACE_KIND
                )
            })
            && fragment.fore_ports.is_empty()
            && fragment.states.is_empty()
            && fragment.shared_pools.is_empty()
            && fragment.execution_regions.is_empty()
            && fragment.execution_fusions.is_empty()
            && fragment.plan_fragments.len() == 1
            && fragment.placements.iter().any(|g| {
                g.kind_id.as_str() == NUMERICAL_FACE_KIND
                    && g.semantic_contract.configuration.iter().any(|f| {
                        f.key == "numerical-demand"
                            && g.configuration
                                .iter()
                                .any(|e| e.key == f.key && e.value != f.default_value)
                    })
            })
    }
    fn current(host: &HostAdvertisement, part: &PlanFragment) -> Result<(), String> {
        if part.host_id != host.host_id
            || part.boot_id != host.boot_id
            || part.offer_generation != host.offer_generation
            || !verify_plan_fragment(part)
        {
            return Err("closed numerical receipt requires verified current Plan/Host/Boot/offer generation".into());
        }
        // Each retained identity has a finite independent extent. The actual
        // complete structural seal is verified, not just a caller's raw ID.
        if [
            part.plan_id.as_str(),
            part.fragment_id.as_str(),
            part.host_id.as_str(),
            part.boot_id.as_str(),
            host.profile.as_str(),
        ]
        .iter()
        .any(|v| v.len() > 128)
        {
            return Err("closed numerical receipt identity extent".into());
        }
        Ok(())
    }
    pub(crate) fn prepare(host: &HostAdvertisement, part: &PlanFragment) -> Result<Self, String> {
        Self::current(host, part)?;
        if !Self::eligible(part) {
            return Err("unsupported closed numerical receipt scope".into());
        }
        #[cfg(test)]
        numerical_back::count_certification(3);
        let evidence = conduit_planner::validate_numerical_consumer_fragment(part)
            .map_err(|why| why.to_string())?;
        if evidence.is_empty() {
            return Err("closed numerical receipt has no checked consuming demand".into());
        }
        let producer = part
            .placements
            .iter()
            .find(|g| g.kind_id.as_str() == NUMERICAL_REALIZE_KIND)
            .ok_or("numerical receipt producer missing")?;
        if producer.placement_id.as_str().len() > 128 {
            return Err("closed numerical placement identity extent".into());
        }
        let back = numerical_back::admitted(producer)?;
        if back.result_bytes().len() > conduit_semantic_catalog::NUMERICAL_RESULT_MAX_BYTES as usize
        {
            return Err("closed numerical receipt backing extent".into());
        }
        Ok(Self {
            plan: part.plan_id.clone(),
            fragment: part.fragment_id.clone(),
            host: host.host_id.clone(),
            boot: host.boot_id.clone(),
            generation: host.offer_generation,
            protocol: host.protocol_version,
            profile: host.profile.clone(),
            placement: producer.placement_id.clone(),
            receipt: back.into_frozen_receipt(),
        })
    }
    pub(crate) fn validate(
        &self,
        host: &HostAdvertisement,
        part: &PlanFragment,
    ) -> Result<(), String> {
        Self::current(host, part)?;
        if self.plan != part.plan_id
            || self.fragment != part.fragment_id
            || self.host != host.host_id
            || self.boot != host.boot_id
            || self.generation != host.offer_generation
            || self.protocol != host.protocol_version
            || self.profile != host.profile
            || !Self::eligible(part)
        {
            return Err("closed numerical receipt scope changed".into());
        }
        Ok(())
    }
    pub(crate) fn placement_id(&self) -> &PlacementId {
        &self.placement
    }
    pub(super) fn matches_placement(&self, placement: &PlannedGear) -> bool {
        self.placement == placement.placement_id
    }
    pub(super) fn budget(&self) -> BackBudget {
        numerical_back::receipt_budget(self.receipt.result_bytes().len())
    }
    pub(super) fn fresh_driver(&self) -> InstalledBack {
        InstalledBack::Numerical(self.receipt.fresh_back())
    }
}
