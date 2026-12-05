//! One current member's exact bytes, attributed without granting an effect.
use super::{FederationPeer, FederationRefusal};
use crate::{BodyId, CurrentMemberContinuity, PartId, MAX_LIFECYCLE_ID_BYTES};
use alloc::string::{String, ToString};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const DOMAIN: &[u8] = b"conduit.body/current-member-payload@1";
const CHALLENGE_DOMAIN: &[u8] = b"conduit.body/current-member-payload-challenge@1";

/// Public facts sent to the member. Copying these facts does not issue a slot.
/// The sender must independently authenticate the recipient and its selected
/// contract before signing; neither this value nor a signature grants a Line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CurrentMemberPayloadChallenge {
    pub body_id: BodyId,
    pub part_id: PartId,
    pub member: FederationPeer,
    pub receiver: FederationPeer,
    pub payload_contract: String,
    pub maximum_payload_bytes: u32,
    /// Digest of receiver-selected scope, independently checked by the sender.
    pub selected_scope: [u8; 32],
    pub nonce: [u8; 32],
    /// Fresh nonce selected and retained by the producer before this challenge.
    pub producer_nonce: [u8; 32],
    pub issued_at_millis: u64,
    pub expires_at_millis: u64,
}

/// Owner-local, non-clonable issuance. Every authentication attempt consumes it.
/// The caller must obtain unpredictable, unique nonces and use monotonic time;
/// constructing another slot with the same nonce is not a retry policy.
pub struct IssuedCurrentMemberPayload {
    challenge: CurrentMemberPayloadChallenge,
}

/// Attribution only. Storage, a Plan, a current Line and effect authority remain
/// separate decisions. The payload is the exact borrowed bytes authenticated.
pub struct AttributedCurrentMemberPayload<'a> {
    challenge: CurrentMemberPayloadChallenge,
    payload: &'a [u8],
}
impl<'a> AttributedCurrentMemberPayload<'a> {
    pub fn challenge(&self) -> &CurrentMemberPayloadChallenge {
        &self.challenge
    }
    pub fn payload(&self) -> &'a [u8] {
        self.payload
    }
}

impl IssuedCurrentMemberPayload {
    /// `member` comes from the owner's admission manager; `receiver` comes from
    /// the actual local identity, never a received challenge. Bounds and contract
    /// are selected by the installed receiver, not supplied by the sender.
    #[allow(clippy::too_many_arguments)] // Independent selected scope and bounded one-use issuance.
    pub fn issue(
        member: &CurrentMemberContinuity,
        receiver: &FederationPeer,
        payload_contract: &str,
        maximum_payload_bytes: u32,
        selected_scope: [u8; 32],
        nonce: [u8; 32],
        producer_nonce: [u8; 32],
        now_millis: u64,
        lifetime_millis: u32,
    ) -> Result<Self, FederationRefusal> {
        let peer = member.peer();
        if [
            member.body_id().as_str(),
            member.part_id().as_str(),
            peer.host_id.as_str(),
            peer.boot_id.as_str(),
            receiver.host_id.as_str(),
            receiver.boot_id.as_str(),
            payload_contract,
        ]
        .iter()
        .any(|id| id.is_empty() || id.len() > MAX_LIFECYCLE_ID_BYTES)
            || peer.offer_generation.0 == 0
            || receiver.offer_generation.0 == 0
            || peer.verifying_key == [0; 32]
            || receiver.verifying_key == [0; 32]
            || peer.host_id == receiver.host_id
            || nonce == [0; 32]
            || producer_nonce == [0; 32]
            || selected_scope == [0; 32]
        {
            return Err(FederationRefusal::ChallengeContextMismatch);
        }
        VerifyingKey::from_bytes(&peer.verifying_key)
            .map_err(|_| FederationRefusal::InvalidPeerKey)?;
        VerifyingKey::from_bytes(&receiver.verifying_key)
            .map_err(|_| FederationRefusal::InvalidPeerKey)?;
        if maximum_payload_bytes == 0 || lifetime_millis == 0 {
            return Err(FederationRefusal::InvalidBounds);
        }
        let expires_at_millis = now_millis
            .checked_add(u64::from(lifetime_millis))
            .ok_or(FederationRefusal::InvalidBounds)?;
        Ok(Self {
            challenge: CurrentMemberPayloadChallenge {
                body_id: member.body_id().clone(),
                part_id: member.part_id().clone(),
                member: peer.clone(),
                receiver: receiver.clone(),
                payload_contract: payload_contract.to_string(),
                maximum_payload_bytes,
                selected_scope,
                nonce,
                producer_nonce,
                issued_at_millis: now_millis,
                expires_at_millis,
            },
        })
    }

    pub fn challenge(&self) -> &CurrentMemberPayloadChallenge {
        &self.challenge
    }

    /// The caller must freshly resolve `member` from current admission custody
    /// and pass the actual current receiver and selected scope immediately before use.
    ///
    /// ```compile_fail
    /// use conduit_body::{CurrentMemberContinuity, FederationPeer, IssuedCurrentMemberPayload};
    /// fn replay(slot: IssuedCurrentMemberPayload, member: &CurrentMemberContinuity, receiver: &FederationPeer) {
    ///     let _ = slot.authenticate(member, receiver, &[1; 32], b"chunk", &[0; 64], 1);
    ///     let _ = slot.authenticate(member, receiver, &[1; 32], b"chunk", &[0; 64], 1);
    /// }
    /// ```
    pub fn authenticate<'a>(
        self,
        member: &CurrentMemberContinuity,
        receiver: &FederationPeer,
        selected_scope: &[u8; 32],
        payload: &'a [u8],
        signature: &[u8],
        now_millis: u64,
    ) -> Result<AttributedCurrentMemberPayload<'a>, FederationRefusal> {
        let c = &self.challenge;
        if &c.body_id != member.body_id()
            || &c.part_id != member.part_id()
            || &c.member != member.peer()
            || &c.receiver != receiver
            || &c.selected_scope != selected_scope
        {
            return Err(FederationRefusal::ChallengeContextMismatch);
        }
        if now_millis < c.issued_at_millis || now_millis >= c.expires_at_millis {
            return Err(FederationRefusal::Expired);
        }
        verify_current_member_payload_signature(c, &c.member.verifying_key, payload, signature)?;
        Ok(AttributedCurrentMemberPayload {
            challenge: self.challenge,
            payload,
        })
    }
}

/// The owner signs this challenge before a producer may respond. Its receiver
/// must be checked against an independently retained pin by the producer.
pub fn current_member_payload_challenge_transcript(
    challenge: &CurrentMemberPayloadChallenge,
) -> [u8; 32] {
    let mut digest = Sha256::new();
    for bytes in [
        CHALLENGE_DOMAIN,
        challenge.body_id.as_str().as_bytes(),
        challenge.part_id.as_str().as_bytes(),
        challenge.member.host_id.as_str().as_bytes(),
        challenge.member.boot_id.as_str().as_bytes(),
        challenge.receiver.host_id.as_str().as_bytes(),
        challenge.receiver.boot_id.as_str().as_bytes(),
        challenge.payload_contract.as_bytes(),
    ] {
        digest.update((bytes.len() as u64).to_le_bytes());
        digest.update(bytes);
    }
    digest.update(conduit_core::PROTOCOL_VERSION.to_le_bytes());
    digest.update(challenge.member.offer_generation.0.to_le_bytes());
    digest.update(challenge.member.verifying_key);
    digest.update(challenge.receiver.offer_generation.0.to_le_bytes());
    digest.update(challenge.receiver.verifying_key);
    digest.update(challenge.maximum_payload_bytes.to_le_bytes());
    digest.update(challenge.selected_scope);
    digest.update(challenge.nonce);
    digest.update(challenge.producer_nonce);
    digest.update(challenge.issued_at_millis.to_le_bytes());
    digest.update(challenge.expires_at_millis.to_le_bytes());
    digest.finalize().into()
}

/// Authenticate the owner challenge under an independently retained pin.
/// This attributes issuance only; it does not establish freshness, authorize a
/// Line, or authorize an effect. Producer freshness requires its own retained
/// nonce and local deadline; Owner timestamps are not a producer clock.
pub fn verify_current_member_payload_challenge(
    challenge: &CurrentMemberPayloadChallenge,
    expected_receiver: &FederationPeer,
    signature: &[u8],
) -> Result<(), FederationRefusal> {
    if &challenge.receiver != expected_receiver {
        return Err(FederationRefusal::ChallengeContextMismatch);
    }
    let key = VerifyingKey::from_bytes(&expected_receiver.verifying_key)
        .map_err(|_| FederationRefusal::InvalidPeerKey)?;
    let signature = Signature::from_slice(signature)
        .map_err(|_| FederationRefusal::MutualAuthenticationFailed)?;
    key.verify_strict(
        &current_member_payload_challenge_transcript(challenge),
        &signature,
    )
    .map_err(|_| FederationRefusal::MutualAuthenticationFailed)
}

/// Digest for a constrained signer after it independently checks its installed
/// member scope, recipient pin, owner signature, contract and bounds.
pub fn current_member_payload_transcript(
    challenge: &CurrentMemberPayloadChallenge,
    payload: &[u8],
) -> Result<[u8; 32], FederationRefusal> {
    let payload_len = u32::try_from(payload.len()).map_err(|_| FederationRefusal::InvalidBounds)?;
    if payload_len == 0 || payload_len > challenge.maximum_payload_bytes {
        return Err(FederationRefusal::InvalidBounds);
    }
    let mut digest = Sha256::new();
    digest.update(DOMAIN);
    digest.update(current_member_payload_challenge_transcript(challenge));
    digest.update((payload.len() as u64).to_le_bytes());
    digest.update(Sha256::digest(payload));
    Ok(digest.finalize().into())
}

/// Check historical producer attribution under an independently supplied key.
/// Freshness and current carrier authority remain the caller's responsibility.
pub fn verify_current_member_payload_signature(
    challenge: &CurrentMemberPayloadChallenge,
    expected_key: &[u8; 32],
    payload: &[u8],
    signature: &[u8],
) -> Result<(), FederationRefusal> {
    if challenge.member.verifying_key != *expected_key {
        return Err(FederationRefusal::ChallengeContextMismatch);
    }
    let transcript = current_member_payload_transcript(challenge, payload)?;
    let signature = Signature::from_slice(signature)
        .map_err(|_| FederationRefusal::MutualAuthenticationFailed)?;
    VerifyingKey::from_bytes(expected_key)
        .map_err(|_| FederationRefusal::InvalidPeerKey)?
        .verify_strict(&transcript, &signature)
        .map_err(|_| FederationRefusal::MutualAuthenticationFailed)
}
