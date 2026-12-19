//! Semantic custody for a co-located ordinary Mask boundary.
use super::super::spoken_mask_calls;
use super::InstalledRemoteFragment;
use crate::{
    direct_spoken_mask_runtime::{DirectSpokenMaskPreparation, DirectSpokenMaskSession},
    spoken_mask_runtime::{SpokenMaskPreparation, SpokenMaskSemanticSession},
};
use conduit_core::ActivePlayIdentity;
use conduit_kernel::scheduler::HostCallRequest;

mod standing_show;

pub(super) fn standing_preparation_bytes(fragment: &conduit_core::PlanFragment) -> usize {
    if fragment.placements.iter().any(|gear| {
        gear.implementation_id.as_str() == conduit_std_offers::STANDING_SPOKEN_SHOW_IMPLEMENTATION
    }) {
        core::mem::size_of::<standing_show::ShowProducer>()
            + conduit_face::MAX_RENDERER_VALUE_BYTES as usize
    } else {
        0
    }
}

#[derive(Default)]
pub(super) enum Session {
    #[default]
    Unbound,
    Direct(Box<DirectSpokenMaskSession>),
    Generated(Box<SpokenMaskSemanticSession>),
    Standing(Box<standing_show::ShowProducer>),
}

impl InstalledRemoteFragment {
    pub(crate) fn bind_direct_spoken_mask(
        &mut self,
        play: &ActivePlayIdentity,
        prepared: DirectSpokenMaskPreparation,
    ) -> Result<(), String> {
        self.require_mask_binding(
            play,
            &prepared.planned_mask.plan,
            conduit_std_offers::DIRECT_FACE_WORDING_OPERATION,
        )?;
        self.spoken_mask = Session::Direct(Box::new(prepared.prepare_session(play.clone())?));
        Ok(())
    }

    pub(crate) fn bind_generative_spoken_mask(
        &mut self,
        play: &ActivePlayIdentity,
        prepared: SpokenMaskPreparation,
    ) -> Result<(), String> {
        self.require_mask_binding(
            play,
            &prepared.planned_mask.plan,
            conduit_std_offers::FACE_REQUEST_OPERATION,
        )?;
        self.spoken_mask = Session::Generated(Box::new(prepared.prepare_session(play.clone())?));
        Ok(())
    }

    pub(crate) fn bind_standing_spoken_mask(
        &mut self,
        play: &ActivePlayIdentity,
        planned: std::sync::Arc<conduit_face::PlannedMaskPlot>,
        body_play: conduit_body::BodyPlayIdentity,
    ) -> Result<(), String> {
        self.require_mask_binding(
            play,
            &planned.plan,
            conduit_std_offers::STANDING_SPOKEN_SHOW_OPERATION,
        )?;
        self.spoken_mask = Session::Standing(Box::new(standing_show::ShowProducer::prepare(
            planned,
            play.clone(),
            body_play,
        )?));
        Ok(())
    }

    fn require_mask_binding(
        &self,
        play: &ActivePlayIdentity,
        plan: &conduit_core::Plan,
        first_operation: &str,
    ) -> Result<(), String> {
        let exact_fragment = plan.fragments.iter().find(|fragment| {
            fragment.fragment_id == self.lowered.identity.fragment_id
                && fragment.host_id == play.host_id
                && fragment.boot_id == play.boot_id
        });
        if !matches!(self.spoken_mask, Session::Unbound)
            || !play.has_canonical_id()
            || play.plan_id != self.lowered.identity.plan_id
            || plan.plan_id != play.plan_id
            || exact_fragment.is_none()
            || !self
                .lowered
                .host_calls
                .iter()
                .any(|call| call.contract_id.as_str() == first_operation)
            || plan.fragments.iter().any(|fragment| {
                fragment.fragment_id != self.lowered.identity.fragment_id
                    && fragment
                        .placements
                        .iter()
                        .flat_map(|placement| &placement.host_calls)
                        .any(|call| spoken_mask_calls::handles(call.contract_id.as_str()))
            })
        {
            return Err("spoken Mask calls differ from the original prepared fragment".into());
        }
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
        if contract == conduit_std_offers::STANDING_SPOKEN_SHOW_OPERATION {
            let Session::Standing(producer) = &mut self.spoken_mask else {
                return Err("standing spoken Show has no exact prepared session".into());
            };
            producer.complete(
                &mut self.scheduler,
                request,
                operation.binding.maximum_output_bytes,
            )?;
            return Ok(true);
        }
        if !spoken_mask_calls::handles(contract) {
            return Ok(false);
        }
        let (direct, generated) = match &mut self.spoken_mask {
            Session::Unbound | Session::Standing(_) => (None, None),
            Session::Direct(direct) => (Some(direct.as_mut()), None),
            Session::Generated(generated) => (None, Some(generated.as_mut())),
        };
        spoken_mask_calls::complete(
            &mut self.scheduler,
            request,
            contract,
            operation.binding.maximum_output_bytes,
            direct,
            generated,
        )?;
        Ok(true)
    }
}
