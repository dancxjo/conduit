//! Validate the initial owner snapshot against the member's committed assignment.
use conduit_body::{
    BodyBiographyEvidence, BodyConversationContext, BodyPlan, BodyPlayIdentity, Wake,
};
use conduit_core::HostId;
use conduit_std_host::StdHost;

pub(crate) fn selects_source(plan: &BodyPlan, host_id: &HostId) -> bool {
    plan.plots
        .iter()
        .map(|plot| &plot.plan)
        .chain(
            plan.mask_topologies
                .iter()
                .flat_map(|topology| &topology.chains)
                .map(|chain| &chain.plan),
        )
        .flat_map(|plan| &plan.fragments)
        .filter(|fragment| &fragment.host_id == host_id)
        .flat_map(|fragment| &fragment.placements)
        .any(|placement| {
            placement.implementation_id.as_str()
                == conduit_std_offers::BODY_CONVERSATION_CONTEXT_STD_IMPLEMENTATION
        })
}

pub(super) fn install_for_commit(
    host: &StdHost,
    wake: &Wake,
    plan: &BodyPlan,
    play: &BodyPlayIdentity,
    biography: &BodyBiographyEvidence,
    context: Option<&BodyConversationContext>,
) -> Result<(), String> {
    let selected = selects_source(plan, &host.advertisement().host_id);
    let context = match (selected, context) {
        (false, None) => return Ok(()),
        (false, Some(_)) => return Err("member Plan did not select the Body context source".into()),
        (true, None) => {
            return Err("selected Body context source needs the committed snapshot".into())
        }
        (true, Some(context)) => context,
    };
    validate_commit_basis(wake, play, biography, context)?;
    host.body_conversation_context_source()
        .ok_or("member IMAGE did not initialize the selected Body context source")?
        .replace(context)
        .map_err(|error| format!("committed Body context refused: {error:?}"))?;
    Ok(())
}

fn validate_commit_basis(
    wake: &Wake,
    play: &BodyPlayIdentity,
    biography: &BodyBiographyEvidence,
    context: &BodyConversationContext,
) -> Result<(), String> {
    if context.body_id != play.body_id
        || context.wake_id != play.wake_id
        || context.wake_sequence != wake.wake_sequence
        || context.current_plan_id.as_ref() != Some(&play.plan_id)
        || context.active_play_id.as_ref() != Some(&play.active_play_id)
        || context.display_name != biography.friendly_name
    {
        return Err(
            "Body context differs from the committed Body, Wake, Plan, Play or name".into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commit_context_refuses_foreign_play_and_name() {
        let (_, session, receipt, _) = super::super::prepared_wire_custody();
        let current = session.realization().unwrap();
        let evidence = session.evidence();
        let context = BodyConversationContext::from_current_body_plan_truth(
            &evidence.friendly_name,
            &evidence.body,
            &current.wake,
            None,
            &current.plan,
            &[],
            1,
        )
        .unwrap();
        let validate = |snapshot: &BodyConversationContext| {
            validate_commit_basis(&current.wake, &receipt.global_play, evidence, snapshot)
        };

        validate(&context).unwrap();
        let mut foreign = context.clone();
        foreign.active_play_id = Some(conduit_core::ActivePlayId::from("play/foreign"));
        assert!(validate(&foreign).is_err());
        let mut foreign = context;
        foreign.display_name.push_str(" foreign");
        assert!(validate(&foreign).is_err());
    }
}
