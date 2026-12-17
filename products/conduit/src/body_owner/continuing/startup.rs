//! Causal startup acknowledgment after the existing owner retention transaction.
use super::*;
use conduit_std_host::body_execution::CommittedBodyStartup;

pub(super) fn needs_startup(plan: &conduit_body::BodyPlan) -> bool {
    plan.plots
        .iter()
        .flat_map(|part| &part.plan.fragments)
        .flat_map(|fragment| &fragment.placements)
        .any(|placement| placement.kind_id.as_str() == "body/wake")
}

pub(in crate::durable_host::owner::controller) fn retain_acknowledgment(
    owner: &mut Owner,
    root: &Path,
    play: BodyPlayIdentity,
    wake: Wake,
) -> Result<Option<CommittedBodyStartup>, String> {
    owner.retain_started(root, play, wake)?;
    let retained = owner
        .session
        .realization()
        .ok_or("retained Started has no realization")?;
    if !needs_startup(&retained.plan) {
        return Ok(None);
    }
    let play = retained
        .play
        .as_ref()
        .ok_or("retained Started has no Play")?;
    CommittedBodyStartup::from_retained(owner.session.evidence(), &retained.plan, play).map(Some)
}

pub(in crate::durable_host::owner::controller) fn publish_conversation_context(
    owner: &Owner,
    source: Option<&conduit_std_host::BodyConversationContextSource>,
) -> Result<(), String> {
    let scope = owner
        .session
        .realization()
        .ok_or("owner Started scope is absent")?;
    let host = owner.host.advertisement();
    let selected = scope
        .plan
        .plots
        .iter()
        .flat_map(|resident| &resident.plan.fragments)
        .filter(|fragment| fragment.host_id == host.host_id)
        .flat_map(|fragment| &fragment.placements)
        .any(|gear| {
            gear.implementation_id.as_str()
                == conduit_std_offers::BODY_CONVERSATION_CONTEXT_STD_IMPLEMENTATION
        });
    if !selected {
        return Ok(());
    }
    let evidence = owner.session.evidence();
    let context = conduit_body::BodyConversationContext::from_current_realization(
        &evidence.friendly_name,
        &evidence.body,
        scope,
        None,
        &[],
        0,
    )
    .map_err(|error| format!("project committed Body conversation context: {error:?}"))?;
    source
        .ok_or("resident Plan selected Body context without an admitted owner source")?
        .replace(&context)
        .map_err(|error| format!("publish committed Body conversation context: {error:?}"))?;
    Ok(())
}
