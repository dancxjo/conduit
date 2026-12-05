//! Domain-separated acknowledgment of exact jointly scoped payload bytes.
use super::{current_member_payload_transcript, CurrentMemberPayloadChallenge};
use super::{FederationPeer, FederationRefusal};
use crate::MAX_LIFECYCLE_ID_BYTES;
use conduit_core::ActivePlayId;
use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};

/// A subscriber to this transcript independently determines when it can
/// acknowledge acceptance. Computing the digest supplies no such evidence.
pub fn current_member_payload_acceptance_transcript(
    challenge: &CurrentMemberPayloadChallenge,
    payload: &[u8],
    accepting_play: &ActivePlayId,
) -> Result<[u8; 32], FederationRefusal> {
    let play = accepting_play.as_str().as_bytes();
    if play.is_empty() || play.len() > MAX_LIFECYCLE_ID_BYTES {
        return Err(FederationRefusal::InvalidBounds);
    }
    let mut digest = Sha256::new();
    digest.update(b"conduit.body/current-member-payload-acceptance@1");
    digest.update(current_member_payload_transcript(challenge, payload)?);
    digest.update((play.len() as u64).to_le_bytes());
    digest.update(play);
    Ok(digest.finalize().into())
}

/// Verify the receiver's acknowledgment for the exact retained attempt and
/// payload. The producer owns the pin, freshness and storage transition.
pub fn verify_current_member_payload_acceptance(
    challenge: &CurrentMemberPayloadChallenge,
    receiver: &FederationPeer,
    payload: &[u8],
    accepting_play: &ActivePlayId,
    signature: &[u8],
) -> Result<(), FederationRefusal> {
    if &challenge.receiver != receiver {
        return Err(FederationRefusal::ChallengeContextMismatch);
    }
    let transcript =
        current_member_payload_acceptance_transcript(challenge, payload, accepting_play)?;
    let key = VerifyingKey::from_bytes(&receiver.verifying_key)
        .map_err(|_| FederationRefusal::InvalidPeerKey)?;
    let signature = Signature::from_slice(signature)
        .map_err(|_| FederationRefusal::MutualAuthenticationFailed)?;
    key.verify_strict(&transcript, &signature)
        .map_err(|_| FederationRefusal::MutualAuthenticationFailed)
}
