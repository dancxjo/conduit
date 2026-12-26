//! One independently verified immutable receipt for a closed ordinary numeric
//! Plan. No reservations, effects or live Back state can survive a Play here.
//! Separate Host-owned retained preparation backing (not a Play reservation):
//! at most two exact-sized immutable receipts of at most NUMERICAL_RESULT_MAX_BYTES (8192) each,
//! five shared and two placement identity strings (128 bytes each), bounded vector/scope and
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
    receipts: Vec<(PlacementId, FrozenNumericalReceipt)>,
}
impl ClosedNumericalScope {
    /// One authored producer (at most two distinct physical realizations) and direct numerical-result Faces, no input, remote,
    /// fused/dynamic machinery, or unsupported other local kinds. Other paths
    /// retain existing independent numerical validation and preparation.
    pub(crate) fn eligible(fragment: &PlanFragment) -> bool {
        let mut numerical = fragment
            .placements
            .iter()
            .filter(|g| g.kind_id.as_str() == NUMERICAL_REALIZE_KIND);
        let Some(first) = numerical.next() else {
            return false;
        };
        let second = numerical.next();
        fragment.placements.len() >= 2
            && fragment.placements.len() <= 32
            && second.is_none_or(|g| g.gear_id == first.gear_id)
            && numerical.next().is_none()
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
        let producers = part
            .placements
            .iter()
            .filter(|g| g.kind_id.as_str() == NUMERICAL_REALIZE_KIND);
        let mut receipts = Vec::with_capacity(producers.clone().count());
        let mut total = 0usize;
        for producer in producers {
            if producer.placement_id.as_str().len() > 128
                || receipts.iter().any(|(id, _)| id == &producer.placement_id)
            {
                return Err("closed numerical placement identity extent or duplicate".into());
            }
            // Exactly two reviewed physical slots; one existing slot remains
            // byte-for-byte ordinary. Fresh Back storage is budgeted separately.
            if receipts.len() >= 2 {
                return Err("closed numerical immutable receipt count".into());
            }
            let back = numerical_back::admitted(producer)?;
            let bytes = back.result_bytes().len();
            total = total
                .checked_add(bytes)
                .ok_or("closed numerical retained receipt backing overflow")?;
            if bytes > conduit_semantic_catalog::NUMERICAL_RESULT_MAX_BYTES as usize
                || total > 2 * conduit_semantic_catalog::NUMERICAL_RESULT_MAX_BYTES as usize
            {
                return Err("closed numerical aggregate receipt backing extent".into());
            }
            receipts.push((producer.placement_id.clone(), back.into_frozen_receipt()));
        }
        Ok(Self {
            plan: part.plan_id.clone(),
            fragment: part.fragment_id.clone(),
            host: host.host_id.clone(),
            boot: host.boot_id.clone(),
            generation: host.offer_generation,
            protocol: host.protocol_version,
            profile: host.profile.clone(),
            receipts,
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
    fn receipt(&self, id: &PlacementId) -> Option<&FrozenNumericalReceipt> {
        self.receipts
            .iter()
            .find(|(placement, _)| placement == id)
            .map(|(_, receipt)| receipt)
    }
    pub(super) fn budget(&self, id: &PlacementId) -> Option<BackBudget> {
        self.receipt(id)
            .map(|receipt| numerical_back::receipt_budget(receipt.result_bytes().len()))
    }
    pub(super) fn fresh_driver(&self, id: &PlacementId) -> Option<InstalledBack> {
        self.receipt(id)
            .map(|receipt| InstalledBack::Numerical(receipt.fresh_back()))
    }
}
