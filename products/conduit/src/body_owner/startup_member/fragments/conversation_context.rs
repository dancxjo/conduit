//! Publish exact Body truth for the conversation-context Gear on the owner.
use super::{FragmentMemberCohort, Owner};
use conduit_body::{BodyConversationContext, BodyConversationHost, Wake};

pub(super) fn prepare(owner: &mut Owner) -> Result<Option<BodyConversationContext>, String> {
    let realization = owner
        .session
        .realization()
        .filter(|realization| realization.play.is_none() && !owner.host.is_playing())
        .ok_or("conversation context requires the retained cohort proposal")?;
    let advertised = owner.host.advertisement();
    let selected = realization.plan.plots.iter().any(|plot| {
        plot.plan.fragments.iter().any(|fragment| {
            fragment.host_id == advertised.host_id
                && fragment.boot_id == advertised.boot_id
                && fragment.offer_generation == advertised.offer_generation
                && fragment.placements.iter().any(|placement| {
                    placement.implementation_id.as_str()
                        == conduit_std_offers::BODY_CONVERSATION_CONTEXT_STD_IMPLEMENTATION
                })
        })
    });
    if !selected {
        return Ok(None);
    }
    let evidence = owner.session.evidence();
    let context = BodyConversationContext::from_wake_truth(
        &evidence.friendly_name,
        &evidence.body,
        &realization.wake,
        revision(&realization.wake),
    )
    .map_err(|error| format!("prepare conversation context: {error:?}"))?;
    owner.host.install_body_conversation_context(&context)?;
    Ok(Some(context))
}

fn revision(wake: &Wake) -> u64 {
    wake.sign_ids.len() as u64
}

impl FragmentMemberCohort {
    pub(super) fn publish_committed_conversation_context(
        &mut self,
        owner: &mut Owner,
    ) -> Result<(), String> {
        let Some(mut context) = self.conversation_context.take() else {
            return Ok(());
        };
        let realization = owner
            .session
            .realization()
            .filter(|realization| realization.play.as_ref() == Some(&self.play))
            .ok_or("conversation context differs from the committed Body Play")?;
        context.basis.revision = revision(&realization.wake);
        context.current_plan_id = Some(self.play.plan_id.clone());
        context.active_play_id = Some(self.play.active_play_id.clone());
        context.hosts = self
            .local
            .iter()
            .map(|local| local.receipt())
            .chain(self.prepared.iter().map(|member| &member.receipt))
            .map(|receipt| BodyConversationHost {
                host_id: receipt.host_id.clone(),
                present: true,
            })
            .collect();
        owner.host.install_body_conversation_context(&context)
    }
}
