//! Refresh the authorization of one committed member on its original carrier.
use super::*;

pub(super) struct PendingRefresh {
    challenge: Box<StartupOwnerChallenge>,
    member_signature: [u8; 64],
}

fn active_challenge(
    member: &MemberRun,
    session_id: [u8; 32],
) -> Result<&StartupOwnerChallenge, String> {
    if member.session.id != session_id
        || member.active_fragments.is_none()
        || member.control.stop_requested()
    {
        return Err("startup refresh requires the current committed member Play".into());
    }
    match &member.authentication {
        Authentication::Authenticated(challenge) => Ok(challenge),
        _ => Err("startup refresh requires an authenticated owner".into()),
    }
}

impl DurableHostRuntime {
    pub(super) fn begin_startup_member_refresh(
        &mut self,
        session_id: [u8; 32],
    ) -> Result<Reply, String> {
        let root = self
            .birth_root
            .as_deref()
            .ok_or("member service has no installed state")?;
        let member = self
            .startup_member
            .as_mut()
            .ok_or("startup session is absent")?;
        let current = active_challenge(member, session_id)?.clone();
        let actual = self.host.advertisement();
        authentication::validate_current(
            &member.session,
            &current,
            actual,
            root,
            &mut member.checked_image,
        )?;
        if member.pending_refresh.is_some() {
            return Err("startup refresh challenge is already pending".into());
        }
        let remaining = member
            .remaining_frames
            .checked_sub(2)
            .ok_or("startup refresh has no admitted frame budget")?;
        let now = crate::durable_host::current_time_millis()?;
        // Reuse the original transcript scope and carry forward the original
        // work budget. A fresh proof changes expiry, not execution authority.
        let mut successor = current.clone();
        successor.federation.expires_at_millis = now
            .checked_add(29_000)
            .filter(|expires| *expires > current.federation.expires_at_millis)
            .ok_or("startup refresh would not extend the current lease")?;
        getrandom::fill(&mut successor.federation.nonce)
            .map_err(|_| "startup refresh randomness unavailable")?;
        if successor.federation.nonce == [0; 32]
            || successor.federation.nonce == current.federation.nonce
        {
            return Err("startup refresh nonce is invalid".into());
        }
        let challenge = Box::new(successor.bind_session()?);
        let custody =
            crate::durable_host::current_joined_startup_custody(root, &mut member.checked_image)?;
        let member_signature = custody.sign_challenge(root, actual, &challenge, now)?;
        member.pending_refresh = Some(PendingRefresh {
            challenge: challenge.clone(),
            member_signature,
        });
        member.remaining_frames = remaining;
        Ok(Reply::Challenge {
            session_id,
            challenge,
            member_signature: Signature(member_signature),
        })
    }

    pub(super) fn complete_startup_member_refresh(
        &mut self,
        session_id: [u8; 32],
        challenge: Box<StartupOwnerChallenge>,
        owner_signature: Signature,
    ) -> Result<Reply, String> {
        let started = std::time::Instant::now();
        let root = self
            .birth_root
            .as_deref()
            .ok_or("member service has no installed state")?;
        let member = self
            .startup_member
            .as_mut()
            .ok_or("startup session is absent")?;
        let current = active_challenge(member, session_id)?.clone();
        let actual = self.host.advertisement();
        if member
            .pending_refresh
            .as_ref()
            .is_none_or(|pending| pending.challenge != challenge)
        {
            return Err("startup refresh response differs from its pending challenge".into());
        }
        let pending = member
            .pending_refresh
            .take()
            .expect("checked single refresh challenge");
        authentication::validate_current_challenges(
            &member.session,
            [&current, &challenge],
            actual,
            root,
            &mut member.checked_image,
        )?;
        let now = crate::durable_host::current_time_millis()?;
        current.validate(&member.session.owner, now)?;
        conduit_body::FederatedReceivingSession::establish(
            challenge.federation.clone(),
            pending.member_signature,
            owner_signature.0,
            now,
        )
        .map_err(|_| "startup refresh failed original owner authentication")?;
        member.authentication = Authentication::Authenticated(challenge);
        eprintln!(
            "rehearsal member refresh committed elapsed_us={}",
            started.elapsed().as_micros()
        );
        Ok(Reply::Refreshed { session_id })
    }
}
