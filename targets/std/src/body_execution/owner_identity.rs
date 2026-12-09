//! One explicitly prepared owner identity with original IMAGE byte custody.
//! Authentication binds a startup scope; it grants no execution or sound.
use crate::{kernel_preparation::ImageMemoryLease, StdHost};
use conduit_body::{
    BodyId, BodyPlayIdentity, CurrentMemberContinuity, FederationChallenge, FederationPeer,
    MembershipCredentialId, PartId, SpawnInvitationSecret, WakeId,
};
use conduit_core::{LineSecurity, PlanId};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[cfg(feature = "member-return-prototype")]
mod image_return;

const MAX_ID_BYTES: usize = 256;
const MAX_AUTH_TTL_MILLIS: u64 = 30_000;
pub const MAXIMUM_STARTUP_EXECUTION_MILLIS: u64 = 900_000;

/// Original owner key custody, created only by explicit local preparation.
/// There is no key accessor, cloning, serialization or arbitrary signing API.
pub struct StartupOwnerIdentity {
    key: SpawnInvitationSecret,
    peer: FederationPeer,
    // The key and its public identity drop before the original charge.
    _memory: Option<ImageMemoryLease>,
}

/// The original Body scope bound to both peers on one selected TLS channel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartupOwnerChallenge {
    pub body_id: BodyId,
    pub wake_id: WakeId,
    pub plan_id: PlanId,
    pub global_play: BodyPlayIdentity,
    pub part_id: PartId,
    pub credential_id: MembershipCredentialId,
    pub member_offer_digest: [u8; 32],
    pub transport_binding_sha256: [u8; 32],
    pub execution_duration_millis: u64,
    pub federation: FederationChallenge,
}

impl StdHost {
    /// Explicit local setup, before a Host loan or Started. The owner retains
    /// this value and returns its existing peer on subsequent setup requests.
    /// Resume and challenge signing never call this constructor.
    pub fn prepare_startup_owner_identity(&self) -> Result<StartupOwnerIdentity, String> {
        let mut entropy = [0; 32];
        if getrandom::fill(&mut entropy).is_err() {
            entropy.fill(0);
            return Err("owner identity randomness unavailable".into());
        }
        let key = SpawnInvitationSecret::from_csprng_bytes(entropy)
            .map_err(|_| "owner identity randomness invalid");
        entropy.fill(0);
        self.prepare_startup_owner_identity_with_key(key?)
    }

    /// Explicitly bind retained local signing custody to this Host's current
    /// Boot. The supplied key grants no independent membership or authority.
    pub fn prepare_startup_owner_identity_with_key(
        &self,
        key: SpawnInvitationSecret,
    ) -> Result<StartupOwnerIdentity, String> {
        self.kernel_resources.require_owner_identity_preparation()?;
        let host = &self.advertisement;
        if !bounded_id(host.host_id.as_str())
            || !bounded_id(host.boot_id.as_str())
            || host.offer_generation.0 == 0
        {
            return Err("owner identity requires the exact current Host incarnation".into());
        }
        // This fixed owner is stored inline by the product Owner. Its only
        // heap owners are the public peer IDs and the one private lease Arc.
        let bytes = core::mem::size_of::<StartupOwnerIdentity>()
            .checked_add(host.host_id.as_str().len())
            .and_then(|n| n.checked_add(host.boot_id.as_str().len()))
            .and_then(|n| n.checked_add(ImageMemoryLease::owned_backing_bytes()))
            .ok_or("owner identity backing overflow")?;
        let memory = if self.kernel_resources.has_image_bounds() {
            Some(self.kernel_resources.fund_tick_preparation(bytes)?)
        } else {
            None
        };
        let peer = FederationPeer {
            host_id: host.host_id.clone(),
            boot_id: host.boot_id.clone(),
            offer_generation: host.offer_generation,
            verifying_key: key.verifying_key(),
        };
        Ok(StartupOwnerIdentity {
            key,
            peer,
            _memory: memory,
        })
    }
}

impl StartupOwnerIdentity {
    pub fn peer(&self) -> &FederationPeer {
        &self.peer
    }

    /// Match one exact recording committed by this identity's original IMAGE.
    /// This is local evidence only: current membership, a planned Line and
    /// authority to acknowledge or retire producer custody remain separate.
    #[cfg(target_os = "linux")]
    pub fn recording_commit_matches(
        &self,
        report: &super::ImageBodyRunReport,
        reference: &[u8],
        content: &[u8],
    ) -> Option<conduit_dht11_observation::recording_publication::RecordedRange> {
        if !self
            ._memory
            .as_ref()?
            .shares_original_counter(&report._memory)
        {
            return None;
        }
        report.recording_commit_matches(reference, content)
    }

    /// Acknowledge the exact attributed recording after this identity's own
    /// selected IMAGE commits the same content and generation.
    #[cfg(target_os = "linux")]
    pub fn sign_recording_acceptance(
        &self,
        member: &CurrentMemberContinuity,
        report: &super::ImageBodyRunReport,
        reference: &conduit_core::BoundedResourceRef,
        attributed: &conduit_body::AttributedCurrentMemberPayload<'_>,
    ) -> Result<[u8; 64], String> {
        let challenge = attributed.challenge();
        if challenge.receiver != self.peer || &challenge.member != member.peer() {
            return Err("recording acceptance differs from attributed Owner or member".into());
        }
        self.sign_recording_commit(member, report, reference, challenge, attributed.payload())
    }

    #[cfg(target_os = "linux")]
    pub fn sign_recovered_recording_acceptance(
        &self,
        member: &CurrentMemberContinuity,
        report: &super::ImageBodyRunReport,
        reference: &conduit_core::BoundedResourceRef,
        challenge: &conduit_body::CurrentMemberPayloadChallenge,
        payload: &[u8],
        producer_signature: &[u8],
    ) -> Result<[u8; 64], String> {
        if challenge.receiver.host_id != self.peer.host_id
            || challenge.receiver.verifying_key != self.peer.verifying_key
            || challenge.member.host_id != member.peer().host_id
            || challenge.member.verifying_key != member.peer().verifying_key
        {
            return Err(
                "recording recovery differs from current Owner or member continuity".into(),
            );
        }
        conduit_body::verify_current_member_payload_signature(
            challenge,
            &member.peer().verifying_key,
            payload,
            producer_signature,
        )
        .map_err(|error| format!("verify recovered recording signature: {error:?}"))?;
        self.sign_recording_commit(member, report, reference, challenge, payload)
    }

    #[cfg(target_os = "linux")]
    fn sign_recording_commit(
        &self,
        member: &CurrentMemberContinuity,
        report: &super::ImageBodyRunReport,
        reference: &conduit_core::BoundedResourceRef,
        challenge: &conduit_body::CurrentMemberPayloadChallenge,
        payload: &[u8],
    ) -> Result<[u8; 64], String> {
        let play = &report.report().play;
        let selected_scope =
            conduit_dht11_observation::recording::recording_reference_scope(reference)
                .map_err(|e| format!("recording acceptance reference: {e:?}"))?;
        if &challenge.body_id != member.body_id()
            || &challenge.part_id != member.part_id()
            || challenge.body_id != play.body_id
            || challenge.payload_contract != "environment/recording-chunk@1"
            || challenge.selected_scope != selected_scope
        {
            return Err("recording acceptance differs from attributed Owner or scope".into());
        }
        let encoded = reference
            .encode()
            .map_err(|e| format!("recording acceptance reference: {e:?}"))?;
        self.recording_commit_matches(report, &encoded, payload)
            .ok_or("recording acceptance has no exact selected IMAGE commit")?;
        let transcript = conduit_body::current_member_payload_acceptance_transcript(
            challenge,
            payload,
            &play.active_play_id,
        )
        .map_err(|e| format!("recording acceptance transcript: {e:?}"))?;
        Ok(self.key.sign(&transcript))
    }

    /// Sign a finite carrier challenge for retained current-member continuity.
    pub fn sign_current_member_carrier(
        &self,
        member: &CurrentMemberContinuity,
        challenge: &FederationChallenge,
        now_millis: u64,
    ) -> Result<[u8; 64], String> {
        if challenge.responder != self.peer
            || &challenge.initiator != member.peer()
            || challenge.line_security != LineSecurity::AuthenticatedEncrypted
            || !bounded_id(challenge.line_id.as_str())
            || !matches_hex_id(
                challenge.session_id.as_str(),
                "member-carrier/sha256:",
                &Sha256::digest(challenge.nonce).into(),
            )
            || challenge.nonce == [0; 32]
            || !(1..=128).contains(&challenge.maximum_frames)
            || !(1..=60_000).contains(&challenge.expires_at_millis.saturating_sub(now_millis))
        {
            return Err("current-member carrier challenge differs from bounded owner scope".into());
        }
        Ok(self
            .key
            .sign(&conduit_body::challenge_transcript_digest(challenge)))
    }

    /// Sign only an owner-issued exact current-member payload challenge.
    /// The caller owns current membership, selected scope, Line and authority.
    pub fn sign_current_member_payload_challenge(
        &self,
        member: &CurrentMemberContinuity,
        issued: &conduit_body::IssuedCurrentMemberPayload,
        now_millis: u64,
    ) -> Result<[u8; 64], String> {
        let c = issued.challenge();
        if c.receiver != self.peer
            || &c.member != member.peer()
            || &c.body_id != member.body_id()
            || &c.part_id != member.part_id()
            || c.selected_scope == [0; 32]
            || c.nonce == [0; 32]
            || c.maximum_payload_bytes == 0
            || !bounded_id(&c.payload_contract)
            || c.issued_at_millis > now_millis
            || c.expires_at_millis <= now_millis
            || c.expires_at_millis.saturating_sub(c.issued_at_millis) > 60_000
        {
            return Err("member payload challenge differs from bounded owner scope".into());
        }
        Ok(self
            .key
            .sign(&conduit_body::current_member_payload_challenge_transcript(
                c,
            )))
    }

    pub fn sign_startup_challenge(
        &self,
        challenge: &StartupOwnerChallenge,
        now_millis: u64,
    ) -> Result<[u8; 64], String> {
        challenge.validate(&self.peer, now_millis)?;
        let transcript = conduit_body::challenge_transcript_digest(&challenge.federation);
        Ok(self.key.sign(&transcript))
    }
}

impl StartupOwnerChallenge {
    /// Bind the caller's exact scope to the existing federation protocol.
    /// Session and Line IDs are derived, never included recursively in the hash.
    pub fn bind_session(mut self) -> Result<Self, String> {
        self.validate_shape()?;
        self.federation.session_id = format!("startup/{}", hex(&self.scope_digest())).into();
        self.federation.line_id = format!("startup-tls/{}", hex(&self.line_digest())).into();
        Ok(self)
    }

    /// The expected owner must come from independent retained pin custody.
    /// The product separately checks current membership, offers and authority.
    pub fn validate(&self, owner: &FederationPeer, now_millis: u64) -> Result<(), String> {
        self.validate_binding(owner)?;
        let expires = self.federation.expires_at_millis;
        if expires <= now_millis || expires - now_millis > MAX_AUTH_TTL_MILLIS {
            return Err(
                "startup authentication challenge expired or exceeds its time bound".into(),
            );
        }
        Ok(())
    }

    /// Return the signed execution deadline for an already committed Play.
    pub fn validate_committed_execution(
        &self,
        owner: &FederationPeer,
        now_millis: u64,
    ) -> Result<u64, String> {
        self.validate_binding(owner)?;
        let deadline = self
            .federation
            .expires_at_millis
            .checked_add(self.execution_duration_millis)
            .ok_or("startup execution deadline overflow")?;
        if deadline <= now_millis {
            return Err("startup execution authorization expired".into());
        }
        Ok(deadline)
    }

    fn validate_binding(&self, owner: &FederationPeer) -> Result<(), String> {
        self.validate_shape()?;
        if &self.federation.responder != owner
            || !matches_hex_id(
                self.federation.session_id.as_str(),
                "startup/",
                &self.scope_digest(),
            )
            || !matches_hex_id(
                self.federation.line_id.as_str(),
                "startup-tls/",
                &self.line_digest(),
            )
        {
            return Err("startup authentication differs from retained owner or exact scope".into());
        }
        Ok(())
    }

    fn validate_shape(&self) -> Result<(), String> {
        let f = &self.federation;
        let ids = [
            self.body_id.as_str(),
            self.wake_id.as_str(),
            self.plan_id.as_str(),
            self.part_id.as_str(),
            self.credential_id.as_str(),
            self.global_play.body_id.as_str(),
            self.global_play.wake_id.as_str(),
            self.global_play.plan_id.as_str(),
            self.global_play.active_play_id.as_str(),
            f.initiator.host_id.as_str(),
            f.initiator.boot_id.as_str(),
            f.responder.host_id.as_str(),
            f.responder.boot_id.as_str(),
        ];
        if ids.iter().any(|id| !bounded_id(id))
            || self.global_play.body_id != self.body_id
            || self.global_play.wake_id != self.wake_id
            || self.global_play.plan_id != self.plan_id
            || f.line_security != LineSecurity::AuthenticatedEncrypted
            || f.initiator.host_id == f.responder.host_id
            || f.initiator.offer_generation.0 == 0
            || f.responder.offer_generation.0 == 0
            || f.initiator.verifying_key == [0; 32]
            || f.responder.verifying_key == [0; 32]
            || f.nonce == [0; 32]
            || !(1..=MAXIMUM_STARTUP_EXECUTION_MILLIS).contains(&self.execution_duration_millis)
            || f.maximum_frames == 0
            || self.member_offer_digest == [0; 32]
            || self.transport_binding_sha256 == [0; 32]
        {
            return Err("startup authentication has an invalid or unrelated scope".into());
        }
        Ok(())
    }

    fn scope_digest(&self) -> [u8; 32] {
        let mut hash = Sha256::new();
        put(&mut hash, "conduit/body-startup-owner-scope/v2");
        for value in [
            self.body_id.as_str(),
            self.wake_id.as_str(),
            self.plan_id.as_str(),
            self.global_play.body_id.as_str(),
            self.global_play.wake_id.as_str(),
            self.global_play.plan_id.as_str(),
            self.global_play.active_play_id.as_str(),
            self.part_id.as_str(),
            self.credential_id.as_str(),
        ] {
            put(&mut hash, value);
        }
        hash.update(self.global_play.play_sequence.to_le_bytes());
        hash.update(self.member_offer_digest);
        hash.update(self.transport_binding_sha256);
        for peer in [&self.federation.initiator, &self.federation.responder] {
            put(&mut hash, peer.host_id.as_str());
            put(&mut hash, peer.boot_id.as_str());
            hash.update(peer.offer_generation.0.to_le_bytes());
            hash.update(peer.verifying_key);
        }
        hash.update(self.federation.nonce);
        hash.update(self.federation.expires_at_millis.to_le_bytes());
        hash.update(self.execution_duration_millis.to_le_bytes());
        hash.update(u64::from(self.federation.maximum_frames).to_le_bytes());
        hash.finalize().into()
    }

    fn line_digest(&self) -> [u8; 32] {
        let mut hash = Sha256::new();
        hash.update(self.transport_binding_sha256);
        hash.update(self.federation.nonce);
        hash.finalize().into()
    }
}

fn bounded_id(value: &str) -> bool {
    !value.is_empty() && value.len() <= MAX_ID_BYTES
}
fn put(hash: &mut Sha256, value: &str) {
    hash.update((value.len() as u32).to_le_bytes());
    hash.update(value.as_bytes());
}
fn hex(bytes: &[u8; 32]) -> String {
    use std::fmt::Write;
    let mut output = String::with_capacity(64);
    for byte in bytes {
        write!(&mut output, "{byte:02x}").expect("String formatting");
    }
    output
}
fn matches_hex_id(value: &str, prefix: &str, bytes: &[u8; 32]) -> bool {
    let Some(text) = value.strip_prefix(prefix) else {
        return false;
    };
    if text.len() != 64 {
        return false;
    }
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    bytes
        .iter()
        .zip(text.as_bytes().as_chunks::<2>().0)
        .all(|(byte, pair)| {
            *pair
                == [
                    DIGITS[usize::from(byte >> 4)],
                    DIGITS[usize::from(byte & 15)],
                ]
        })
}

#[cfg(test)]
mod tests;
