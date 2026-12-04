//! Narrow signing of a producer-owned, sealed recording using installed custody.
//! The caller must already own the pending generation and selected Plan/Play.
use super::*;
use conduit_body::CurrentMemberPayloadChallenge;
use conduit_dht11_observation::recording::{
    PendingRecordingSnapshot, RecordingContext, MAXIMUM_CHUNK_BYTES,
};

const CONTRACT: &str = "environment/recording-chunk@1";
const MAXIMUM_LIFETIME_MILLIS: u64 = 60_000;

/// One producer-local, finite challenge request. The nonce must be sent over
/// the independently authorized carrier before accepting an Owner challenge.
/// Consuming this value prevents replay even when validation fails.
#[allow(dead_code)] // The installed recording carrier is not wired yet.
pub(in crate::durable_host) struct PendingProducerChallenge {
    nonce: [u8; 32],
    deadline: std::time::Instant,
}
#[allow(dead_code)]
impl PendingProducerChallenge {
    pub(in crate::durable_host) fn begin() -> Result<Self, String> {
        let mut nonce = [0; 32];
        getrandom::fill(&mut nonce).map_err(|error| error.to_string())?;
        if nonce == [0; 32] {
            return Err("producer challenge nonce unavailable".into());
        }
        Ok(Self {
            nonce,
            deadline: std::time::Instant::now() + std::time::Duration::from_secs(10),
        })
    }
    pub(in crate::durable_host) fn nonce(&self) -> [u8; 32] {
        self.nonce
    }
}

/// Sign only the bytes retained in `pending`, never caller-supplied bytes. This
/// is authentication, not a Line, a storage grant, a commit or an ACK. The
/// selected context must come from the producer's own active Plan/Play custody.
#[allow(dead_code, clippy::too_many_arguments)] // Staged until the installed producer owns the call.
pub(in crate::durable_host) fn sign_pending_recording(
    state: &Path,
    credential: &MembershipCredential,
    actual: &HostAdvertisement,
    context: RecordingContext<'_>,
    pending: &PendingRecordingSnapshot,
    challenge: &CurrentMemberPayloadChallenge,
    owner_signature: &[u8],
    producer_challenge: PendingProducerChallenge,
) -> Result<[u8; 64], String> {
    let installation = super::super::read_installation(&state.join("installation.json"))?;
    if super::super::load_joined_credential(state, &installation)? != *credential {
        return Err("recording credential differs from installed membership".into());
    }
    validate_member_scope(state, credential)?;
    let selected_owner = super::super::owner_pin::selected_owner(state)?;
    let record = read(&state.join("body").join(PATH))?;
    let key = SpawnInvitationSecret::from_csprng_bytes(record.secret)
        .map_err(|_| "invalid retained continuity key")?;
    if actual.protocol_version != conduit_core::PROTOCOL_VERSION
        || actual.offer_generation.0 == 0
        || actual.host_id != credential.host_id
        || actual.boot_id != credential.boot_id
        || context.host != &actual.host_id
        || context.boot != &actual.boot_id
        || !pending.matches_context(context)
        || challenge.body_id != credential.body_id
        || challenge.part_id != credential.part_id
        || challenge.member.host_id != actual.host_id
        || challenge.member.boot_id != actual.boot_id
        || challenge.member.offer_generation != actual.offer_generation
        || challenge.member.verifying_key != key.verifying_key()
        || challenge.receiver != selected_owner
        || challenge.payload_contract != CONTRACT
        || challenge.selected_scope != pending.reference_scope()
    {
        return Err("recording challenge differs from retained producer and owner scope".into());
    }
    if producer_challenge.nonce != challenge.producer_nonce
        || std::time::Instant::now() >= producer_challenge.deadline
        || challenge.nonce == [0; 32]
        || challenge.maximum_payload_bytes == 0
        || challenge.maximum_payload_bytes > MAXIMUM_CHUNK_BYTES as u32
        || challenge.issued_at_millis >= challenge.expires_at_millis
        || challenge
            .expires_at_millis
            .saturating_sub(challenge.issued_at_millis)
            > MAXIMUM_LIFETIME_MILLIS
    {
        return Err("recording challenge exceeds finite producer bounds".into());
    }
    conduit_body::verify_current_member_payload_challenge(
        challenge,
        &selected_owner,
        owner_signature,
    )
    .map_err(|e| format!("owner recording challenge: {e:?}"))?;
    let digest =
        conduit_body::current_member_payload_transcript(challenge, pending.content().as_bytes())
            .map_err(|e| format!("recording attribution: {e:?}"))?;
    if std::time::Instant::now() >= producer_challenge.deadline {
        return Err("producer recording challenge expired before signing".into());
    }
    Ok(key.sign(&digest))
}

#[cfg(test)]
#[path = "recording/tests.rs"]
mod tests;
