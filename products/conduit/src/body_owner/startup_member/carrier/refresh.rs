//! Renew the exact already committed carrier before its signed lease expires.
use super::*;

const REFRESH_LEAD_MILLIS: u64 = 8_000;
const REFRESH_READ_LIMIT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy)]
enum RefreshReply {
    Challenge,
    Acknowledgment,
}

impl RefreshReply {
    fn failure(self, error: ReceiveError) -> &'static str {
        match (self, error) {
            (Self::Challenge, ReceiveError::Waiting) => "startup refresh challenge timed out",
            (Self::Challenge, ReceiveError::Unknown) => "startup refresh challenge outcome unknown",
            (Self::Challenge, ReceiveError::Malformed) => {
                "startup refresh challenge reply malformed"
            }
            (Self::Acknowledgment, ReceiveError::Waiting) => {
                "startup refresh acknowledgment timed out"
            }
            (Self::Acknowledgment, ReceiveError::Unknown) => {
                "startup refresh acknowledgment outcome unknown"
            }
            (Self::Acknowledgment, ReceiveError::Malformed) => {
                "startup refresh acknowledgment reply malformed"
            }
        }
    }
}

impl Carrier {
    pub(in super::super) fn refresh_if_due(
        &mut self,
        owner: &Owner,
        selection: &StartupMemberSelection,
        deadline: Instant,
    ) -> Result<(), String> {
        let active = self
            .authenticated
            .as_ref()
            .ok_or("committed carrier has no lease")?;
        let now = crate::durable_host::current_time_millis()?;
        let expiry = active.federation.expires_at_millis;
        let left = expiry
            .checked_sub(now)
            .filter(|left| *left > 0)
            .ok_or("committed carrier lease expired before refresh")?;
        if left > REFRESH_LEAD_MILLIS
            || deadline.saturating_duration_since(Instant::now()) < Duration::from_millis(left)
        {
            return Ok(());
        }
        let previous = active.clone();
        self.send_command(&Command::BeginRefresh {
            session_id: self.session_id,
        })?;
        let Reply::Challenge {
            session_id,
            challenge,
            member_signature,
        } = self.receive_refresh(expiry, RefreshReply::Challenge)?
        else {
            return Err("startup refresh requires a fresh member challenge".into());
        };
        let now = crate::durable_host::current_time_millis()?;
        previous.validate(&owner.member_carrier_peer()?, now)?;
        if session_id != self.session_id || !is_exact_successor(&previous, &challenge) {
            return Err("startup refresh changed the retained carrier scope".into());
        }
        let owner_signature = owner.sign_committed_member_refresh(selection, &challenge, now)?;
        conduit_body::FederatedReceivingSession::establish(
            challenge.federation.clone(),
            member_signature.0,
            owner_signature,
            now,
        )
        .map_err(|_| "startup refresh member key proof failed")?;
        self.send_command(&Command::Refresh {
            session_id,
            challenge: challenge.clone(),
            owner_signature: Signature(owner_signature),
        })?;
        match self.receive_refresh(expiry, RefreshReply::Acknowledgment)? {
            Reply::Refreshed { session_id } if session_id == self.session_id => {
                self.authenticated = Some(challenge);
                Ok(())
            }
            _ => Err("startup refresh acknowledgment differs from the retained carrier".into()),
        }
    }

    fn receive_refresh(&mut self, expiry: u64, phase: RefreshReply) -> Result<Reply, String> {
        let now = crate::durable_host::current_time_millis()?;
        let left = expiry
            .checked_sub(now)
            .filter(|left| *left > 0)
            .ok_or("committed carrier lease expired during refresh")?;
        self.line
            .set_read_timeout(Some(
                self.timeout
                    .min(REFRESH_READ_LIMIT)
                    .min(Duration::from_millis(left)),
            ))
            .map_err(|_| "startup refresh timeout unavailable")?;
        self.receive_reply()
            .map_err(|error| phase.failure(error).into())
    }
}

fn is_exact_successor(previous: &StartupOwnerChallenge, successor: &StartupOwnerChallenge) -> bool {
    let old = &previous.federation;
    let next = &successor.federation;
    if next.expires_at_millis <= old.expires_at_millis || next.nonce == old.nonce {
        return false;
    }
    let mut expected = previous.clone();
    expected.federation.expires_at_millis = next.expires_at_millis;
    expected.federation.nonce = next.nonce;
    expected
        .bind_session()
        .is_ok_and(|expected| expected == *successor)
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_body::FederationPeer;
    use conduit_core::{LineSecurity, OfferGeneration};

    #[test]
    fn interrupted_refresh_preserves_the_failed_reply_phase_and_kind() {
        assert_eq!(
            RefreshReply::Challenge.failure(ReceiveError::Waiting),
            "startup refresh challenge timed out"
        );
        assert_eq!(
            RefreshReply::Acknowledgment.failure(ReceiveError::Unknown),
            "startup refresh acknowledgment outcome unknown"
        );
        assert_eq!(
            RefreshReply::Acknowledgment.failure(ReceiveError::Malformed),
            "startup refresh acknowledgment reply malformed"
        );
    }

    #[test]
    fn refresh_cannot_replace_the_selected_play_transport_or_budget() {
        let peer = |name: &str, key| FederationPeer {
            host_id: name.into(),
            boot_id: format!("{name}/boot").into(),
            offer_generation: OfferGeneration(1),
            verifying_key: [key; 32],
        };
        let previous = StartupOwnerChallenge {
            body_id: serde_json::from_str("\"body\"").unwrap(),
            wake_id: serde_json::from_str("\"wake\"").unwrap(),
            plan_id: "plan".into(),
            global_play: BodyPlayIdentity {
                active_play_id: "play".into(),
                body_id: serde_json::from_str("\"body\"").unwrap(),
                wake_id: serde_json::from_str("\"wake\"").unwrap(),
                plan_id: "plan".into(),
                play_sequence: 1,
            },
            part_id: serde_json::from_str("\"part\"").unwrap(),
            credential_id: serde_json::from_str("\"credential\"").unwrap(),
            member_offer_digest: [1; 32],
            transport_binding_sha256: [2; 32],
            federation: FederationChallenge {
                session_id: "pending".into(),
                line_id: "pending".into(),
                line_security: LineSecurity::AuthenticatedEncrypted,
                initiator: peer("member", 3),
                responder: peer("owner", 4),
                nonce: [5; 32],
                expires_at_millis: 10_000,
                maximum_frames: 256,
            },
        }
        .bind_session()
        .unwrap();
        let mut next = previous.clone();
        next.federation.nonce = [6; 32];
        next.federation.expires_at_millis = 20_000;
        let next = next.bind_session().unwrap();
        assert!(is_exact_successor(&previous, &next));
        assert!(!is_exact_successor(&next, &previous));
        assert!(!is_exact_successor(&next, &next));

        let mut changed = next.clone();
        changed.global_play.play_sequence += 1;
        assert!(!is_exact_successor(
            &previous,
            &changed.bind_session().unwrap()
        ));
        let mut changed = next.clone();
        changed.transport_binding_sha256 = [7; 32];
        assert!(!is_exact_successor(
            &previous,
            &changed.bind_session().unwrap()
        ));
        let mut changed = next;
        changed.federation.maximum_frames += 1;
        assert!(!is_exact_successor(
            &previous,
            &changed.bind_session().unwrap()
        ));
    }
}
