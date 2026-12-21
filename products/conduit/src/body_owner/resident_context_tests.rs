//! Verify the already-published context independently of the model's wording.
use super::Owner;
use conduit_body::{
    BodyConversationContext, HostPresenceClock, HostPresenceClockScale, HostPresenceTable,
};
use conduit_std_host::{BodyConversationContextReplacement, BodyConversationContextSource};

pub(super) fn assert_started(owner: &Owner, mailbox: &BodyConversationContextSource) {
    let active = owner.session.realization().unwrap();
    let evidence = owner.session.evidence();
    let clock = HostPresenceClock::new(
        active.wake.wake_id.as_str().into(),
        HostPresenceClockScale::Milliseconds,
        1,
        0,
    )
    .unwrap();
    let presence = HostPresenceTable::new(evidence.body_id.clone(), clock, 30_000).unwrap();
    let expected = BodyConversationContext::from_current_body_plan_truth(
        &evidence.friendly_name,
        &evidence.body,
        &active.wake,
        &presence,
        &active.plan,
        &[],
        1,
    )
    .unwrap();
    assert_eq!(
        expected.current_plan_id.as_ref(),
        Some(&active.plan.plan_id)
    );
    assert_eq!(
        expected.active_play_id.as_ref(),
        Some(&active.play.as_ref().unwrap().active_play_id)
    );
    // A missing update would publish here. Different bytes at the same basis refuse.
    assert_eq!(
        mailbox.replace(&expected),
        Ok(BodyConversationContextReplacement::Coalesced)
    );
}
