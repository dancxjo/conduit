//! Semantic custody for a co-located ordinary Mask boundary.
use super::super::spoken_mask_calls;
use super::InstalledRemoteFragment;
use crate::direct_spoken_mask_runtime::{DirectSpokenMaskPreparation, DirectSpokenMaskSession};
use conduit_core::ActivePlayIdentity;
use conduit_kernel::scheduler::HostCallRequest;

pub(super) type DirectSession = Option<Box<DirectSpokenMaskSession>>;

impl InstalledRemoteFragment {
    pub(crate) fn bind_direct_spoken_mask(
        &mut self,
        play: &ActivePlayIdentity,
        prepared: DirectSpokenMaskPreparation,
    ) -> Result<(), String> {
        let plan = &prepared.planned_mask.plan;
        if self.direct_spoken_mask.is_some()
            || !play.has_canonical_id()
            || play.plan_id != self.lowered.identity.plan_id
            || plan.plan_id != play.plan_id
            || !plan.fragments.iter().any(|fragment| {
                fragment.fragment_id == self.lowered.identity.fragment_id
                    && fragment.host_id == play.host_id
                    && fragment.boot_id == play.boot_id
            })
            || !self.lowered.host_calls.iter().any(|call| {
                call.contract_id.as_str() == conduit_std_offers::DIRECT_FACE_WORDING_OPERATION
            })
        {
            return Err("direct spoken Mask differs from the original prepared fragment".into());
        }
        self.direct_spoken_mask = Some(Box::new(prepared.prepare_session(play.clone())?));
        Ok(())
    }

    pub(crate) fn complete_spoken_mask_call(
        &mut self,
        request: HostCallRequest,
    ) -> Result<bool, String> {
        let operation = self
            .lowered
            .host_calls
            .iter()
            .find(|operation| operation.node == request.node && operation.call == request.call)
            .ok_or("spoken Mask request has no exact lowered operation")?;
        let contract = operation.contract_id.as_str();
        if !spoken_mask_calls::handles(contract) {
            return Ok(false);
        }
        spoken_mask_calls::complete(
            &mut self.scheduler,
            request,
            contract,
            operation.binding.maximum_output_bytes,
            self.direct_spoken_mask.as_deref_mut(),
            None,
        )?;
        Ok(true)
    }
}
