//! Advance the supervisor's pre-Play snapshot only after the owner acknowledges
//! the exact Started transition. No model response can supply lifecycle facts.
use super::{BodyConversationContextPoll, BodyConversationContextSource};
use conduit_body::{BodyPlayIdentity, Wake, WakeLifecycle, WakePlanState};

impl BodyConversationContextSource {
    pub(crate) fn acknowledge_started(
        &self,
        play: &BodyPlayIdentity,
        wake: &Wake,
    ) -> Result<(), String> {
        if wake.lifecycle != WakeLifecycle::Playing
            || wake.body_id != play.body_id
            || wake.wake_id != play.wake_id
            || !wake.plans.iter().any(|entry| {
                entry.state == WakePlanState::Playing
                    && entry.plan_id == play.plan_id
                    && entry.active_play_id.as_ref() == Some(&play.active_play_id)
            })
        {
            return Err("Chat context requires the acknowledged Body Play".into());
        }
        let BodyConversationContextPoll::Current { value, .. } =
            self.poll_after(None, conduit_chat::decode_body_conversation_context)
        else {
            return Err("Chat context unavailable at Body start".into());
        };
        let mut context = value.map_err(|why| format!("Chat start context: {why:?}"))?;
        if context.body_id != play.body_id
            || context.wake_id != play.wake_id
            || context.wake_sequence != wake.wake_sequence
        {
            return Err("Chat context belongs to a different Wake".into());
        }
        if context.current_plan_id.as_ref() == Some(&play.plan_id)
            && context.active_play_id.as_ref() == Some(&play.active_play_id)
        {
            return Ok(());
        }
        context.basis.revision = context
            .basis
            .revision
            .checked_add(1)
            .ok_or("Chat context revision exhausted")?;
        context.current_plan_id = Some(play.plan_id.clone());
        context.active_play_id = Some(play.active_play_id.clone());
        context.recent_sign_ids = wake
            .sign_ids
            .iter()
            .rev()
            .take(conduit_body::MAXIMUM_CONVERSATION_SIGNS)
            .cloned()
            .collect();
        context.recent_sign_ids.reverse();
        self.replace(&context)
            .map_err(|why| format!("Chat Started publication: {why:?}"))?;
        Ok(())
    }
}
