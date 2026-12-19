//! Deliver the selected Chat Fore to the installed owner's ordinary Body Face.
use super::Owner;
use conduit_body::{BodyPlan, BodyPlayIdentity};
use conduit_core::{ConnectionTrack, FragmentId, HostAdvertisement, PlanId, PortDirection, PortId};
use conduit_face::FaceContributionBasis;
use conduit_std_host::{
    body_execution::PreparedChatReceipts, CommittedMemberFragments,
    MemberFragmentPreparationReceipt, RunControl,
};

pub(super) struct CohortChatFace {
    fragment: FragmentId,
    plan: PlanId,
    port: PortId,
    basis: FaceContributionBasis,
    receipts: Option<PreparedChatReceipts>,
}

impl CohortChatFace {
    pub(super) fn prepare(
        plan: &BodyPlan,
        play: &BodyPlayIdentity,
        host: &HostAdvertisement,
        control: &RunControl,
    ) -> Result<Option<Self>, String> {
        let mut selected = None;
        for part in &plan.plots {
            for fragment in &part.plan.fragments {
                if fragment.host_id != host.host_id
                    || fragment.boot_id != host.boot_id
                    || fragment.offer_generation != host.offer_generation
                {
                    continue;
                }
                for port in &fragment.fore_ports {
                    if port.direction != PortDirection::Output
                        || port.track != ConnectionTrack::Payload
                        || port.gear_port_id.as_str() != "face"
                        || port.value_kind.as_str() != conduit_face::FACE_VALUE_KIND
                        || port.selected_line.is_some()
                        || !fragment.placements.iter().any(|gear| {
                            gear.placement_id == port.placement_id
                                && matches!(
                                    gear.implementation_id.as_str(),
                                    conduit_std_offers::NATIVE_CHAT_STATE_IMPLEMENTATION
                                        | conduit_std_offers::NATIVE_CHAT_AUTHORED_STATE_IMPLEMENTATION
                                )
                        })
                    {
                        continue;
                    }
                    if selected.is_some() {
                        return Err("cohort requires one selected coordinator Chat Face".into());
                    }
                    selected = Some(Self {
                        fragment: fragment.fragment_id.clone(),
                        plan: fragment.plan_id.clone(),
                        port: port.front_port_id.clone(),
                        receipts: prepare_chat_receipts(fragment, play, control)?,
                        basis: FaceContributionBasis {
                            checked_plot_id: part.plot.checked_plot_id.clone(),
                            plan_id: play.plan_id.clone(),
                            active_play_id: play.active_play_id.clone(),
                            required_interaction_context: None,
                        },
                    });
                }
            }
        }
        Ok(selected)
    }

    pub(super) fn receipts(&self) -> Option<&PreparedChatReceipts> {
        self.receipts.as_ref()
    }

    pub(super) fn input_for(
        &self,
        receipt: &MemberFragmentPreparationReceipt,
    ) -> Option<(usize, PreparedChatReceipts)> {
        let index = receipt
            .fragments
            .iter()
            .position(|part| part.fragment_id == self.fragment && part.play.plan_id == self.plan)?;
        Some((index, self.receipts.clone()?))
    }

    pub(super) fn deliver(
        &self,
        owner: &mut Owner,
        receipt: &MemberFragmentPreparationReceipt,
        active: &mut CommittedMemberFragments,
    ) -> Result<bool, String> {
        let index = receipt
            .fragments
            .iter()
            .position(|part| part.fragment_id == self.fragment && part.play.plan_id == self.plan)
            .ok_or("cohort Chat has no exact prepared fragment")?;
        let fragment = active
            .get_mut(index)
            .filter(|fragment| fragment.identity() == &receipt.fragments[index].play)
            .ok_or("cohort Chat fragment differs from its preparation receipt")?;
        let mut delivery = Ok(());
        let advanced = fragment.runtime_mut().deliver_local_fore(
            &self.port,
            ConnectionTrack::Payload,
            |_, _, bytes| {
                delivery = owner.retain_current_chat_face(
                    &receipt.global_play,
                    &self.basis,
                    self.receipts.clone(),
                    bytes,
                );
                delivery.is_ok()
            },
        )?;
        delivery?;
        Ok(advanced)
    }
}

fn prepare_chat_receipts(
    fragment: &conduit_core::PlanFragment,
    play: &BodyPlayIdentity,
    control: &RunControl,
) -> Result<Option<PreparedChatReceipts>, String> {
    let mut ports = fragment.fore_ports.iter().filter(|port| {
        port.direction == PortDirection::Input
            && port.track == ConnectionTrack::Payload
            && port.selected_line.is_none()
            && port.gear_port_id.as_str() == "interaction"
            && port.value_kind.as_str() == conduit_face::FACE_INTERACTION_VALUE_KIND
            && fragment.placements.iter().any(|gear| {
                gear.placement_id == port.placement_id
                    && gear.implementation_id.as_str()
                        == conduit_std_offers::NATIVE_CHAT_SUBMIT_IMPLEMENTATION
            })
    });
    let Some(port) = ports.next() else {
        return Ok(None);
    };
    if ports.next().is_some() {
        return Err("cohort Chat requires one exact local interaction Fore".into());
    }
    PreparedChatReceipts::prepare_cohort_fragment(
        fragment,
        port.front_port_id.as_str(),
        control.clone(),
        &format!("{}/chat", play.active_play_id.as_str()),
    )
    .map(Some)
}
