//! Bind a planned fragment to its exact boot-scoped preparation.
use conduit_core::{
    ActivePlayIdentity, BootId, FragmentId, HostId, OfferGeneration, PlanFragment, PlanId,
};
use conduit_std_host::MemberFragmentPreparationReceipt;

/// A planned output fragment, bound to the exact member preparation receipt.
pub(super) struct ReadingEndpoint {
    pub(super) fragment: FragmentId,
    pub(super) plan: PlanId,
    pub(super) host: HostId,
    pub(super) boot: BootId,
    pub(super) generation: OfferGeneration,
}

impl ReadingEndpoint {
    pub(super) fn from_fragment(fragment: &PlanFragment) -> Self {
        Self {
            fragment: fragment.fragment_id.clone(),
            plan: fragment.plan_id.clone(),
            host: fragment.host_id.clone(),
            boot: fragment.boot_id.clone(),
            generation: fragment.offer_generation,
        }
    }

    pub(super) fn is_member(&self, receipt: &MemberFragmentPreparationReceipt) -> bool {
        receipt.host_id == self.host
            && receipt.boot_id == self.boot
            && receipt.offer_generation == self.generation
    }

    pub(super) fn prepared<'a>(
        &self,
        receipt: &'a MemberFragmentPreparationReceipt,
    ) -> Result<(usize, &'a ActivePlayIdentity), String> {
        if !self.is_member(receipt) {
            return Err("spoken reading preparation differs from the selected Host offer".into());
        }
        let mut entries = receipt
            .fragments
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.fragment_id == self.fragment);
        let (index, entry) = entries
            .next()
            .ok_or("spoken reading has no exact prepared output fragment")?;
        let play = &entry.play;
        if entries.next().is_some()
            || play.plan_id != self.plan
            || play.host_id != self.host
            || play.boot_id != self.boot
            || !play.has_canonical_id()
        {
            return Err(
                "spoken reading preparation differs from the selected fragment Play".into(),
            );
        }
        Ok((index, play))
    }
}
