//! Project and preflight the bounded snapshot for selected Commit recipients.
use super::{Carrier, PreparedFragmentMember};

pub(super) fn encode_all(
    members: &[PreparedFragmentMember],
    biography: &conduit_body::BodyBiographyEvidence,
    plan: &conduit_body::BodyPlan,
    context: Option<&conduit_body::BodyConversationContext>,
) -> Result<Vec<usize>, String> {
    members
        .iter()
        .map(|member| {
            let (workspace, session_id) = member.carrier.commit_workspace();
            let selected = selects_context_source(member, plan)
                .then_some(context)
                .flatten();
            Carrier::encode_fragment_commit(
                &workspace,
                session_id,
                &member.receipt,
                biography,
                selected,
            )
        })
        .collect()
}

fn selects_context_source(member: &PreparedFragmentMember, plan: &conduit_body::BodyPlan) -> bool {
    crate::durable_host_control::startup_member::conversation_context::selects_source(
        plan,
        &member.receipt.host_id,
    )
}

pub(super) fn project_commit_context(
    members: &[PreparedFragmentMember],
    biography: &conduit_body::BodyBiographyEvidence,
    wake: &conduit_body::Wake,
    plan: &conduit_body::BodyPlan,
) -> Result<Option<conduit_body::BodyConversationContext>, String> {
    if !members
        .iter()
        .any(|member| selects_context_source(member, plan))
    {
        return Ok(None);
    }
    let snapshot = conduit_body::BodyConversationContext::from_current_body_plan_truth(
        &biography.friendly_name,
        &biography.body,
        wake,
        None,
        plan,
        &[],
        wake.sign_ids.len() as u64,
    )
    .map_err(|error| format!("initial Body context projection refused: {error:?}"))?;
    conduit_chat::encode_body_conversation_context(&snapshot).map_err(|error| {
        format!("initial Body context exceeds its admitted value bound: {error:?}")
    })?;
    Ok(Some(snapshot))
}
