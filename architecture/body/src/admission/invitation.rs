use alloc::string::String;
use conduit_core::{BootId, HostAdvertisement, HostId, OfferGeneration};
use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};

use super::{
    admission_transcript, verify_signature, AdmissionManager, AdmissionRefusal, AdmissionSigns,
    MembershipCredential, ADMISSION_SIGNATURE_BYTES, MAX_ADMISSION_ATTEMPTS,
    MAX_ADMISSION_RECEIPTS, MAX_SPAWN_INVITATIONS, MAX_SPAWN_INVITATION_TTL_MILLIS,
};
use crate::identity::bind_identity;
use crate::{AdmissionId, BodyId, BodyMembership, SpawnInvitationId};

#[derive(Clone, PartialEq, Eq)]
pub struct SpawnInvitationSecret(pub(super) [u8; 32]);

impl core::fmt::Debug for SpawnInvitationSecret {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str("SpawnInvitationSecret([REDACTED])")
    }
}

impl SpawnInvitationSecret {
    pub fn from_csprng_bytes(bytes: [u8; 32]) -> Result<Self, AdmissionRefusal> {
        if bytes == [0; 32] {
            return Err(AdmissionRefusal::WeakSecret);
        }
        Ok(Self(bytes))
    }

    pub fn sign(&self, transcript: &[u8; 32]) -> [u8; ADMISSION_SIGNATURE_BYTES] {
        use ed25519_dalek::Signer;
        SigningKey::from_bytes(&self.0).sign(transcript).to_bytes()
    }

    /// Public transport identity; private signing material remains in custody.
    pub fn verifying_key(&self) -> [u8; 32] {
        SigningKey::from_bytes(&self.0).verifying_key().to_bytes()
    }

    /// Copies the secret into an exact target-provisioning buffer.
    ///
    /// This is only for an admitted local deployment mechanism that must place
    /// a self-joining invitation into a fresh spore. Callers must zero the
    /// returned buffer immediately after transfer and must never log it.
    pub fn copy_for_target_provisioning(&self) -> [u8; 32] {
        self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpawnInvitation {
    pub invitation_id: SpawnInvitationId,
    pub body_id: BodyId,
    pub nonce: [u8; 32],
    pub issued_at_millis: u64,
    pub expires_at_millis: u64,
    pub secret: SpawnInvitationSecret,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpawnInvitationClaim {
    pub invitation_id: SpawnInvitationId,
    pub body_id: BodyId,
    pub nonce: [u8; 32],
    pub expires_at_millis: u64,
}

impl SpawnInvitationClaim {
    /// Validate the portable, public portion before a host elects to sign it.
    /// This grants no membership, presence, or authority.
    pub fn inspect(&self, now_millis: u64) -> Result<(), AdmissionRefusal> {
        crate::identity::validate_ids(&[self.invitation_id.as_str(), self.body_id.as_str()])?;
        if self.nonce == [0; 32] {
            return Err(AdmissionRefusal::StaleNonce);
        }
        if self.expires_at_millis <= now_millis {
            return Err(AdmissionRefusal::Expired);
        }
        Ok(())
    }

    pub fn signing_transcript(
        &self,
        host_id: &HostId,
        boot_id: &BootId,
        offer_generation: OfferGeneration,
    ) -> [u8; 32] {
        admission_transcript(
            "spawn-invitation-v1",
            &self.body_id,
            self.invitation_id.as_str(),
            host_id.as_str(),
            boot_id.as_str(),
            offer_generation,
            &self.nonce,
            self.expires_at_millis,
        )
    }
}

impl SpawnInvitation {
    pub fn claim(&self) -> SpawnInvitationClaim {
        SpawnInvitationClaim {
            invitation_id: self.invitation_id.clone(),
            body_id: self.body_id.clone(),
            nonce: self.nonce,
            expires_at_millis: self.expires_at_millis,
        }
    }

    pub fn signing_transcript(
        &self,
        host_id: &HostId,
        boot_id: &BootId,
        offer_generation: OfferGeneration,
    ) -> [u8; 32] {
        self.claim()
            .signing_transcript(host_id, boot_id, offer_generation)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct SpawnAdmissionProof {
    pub invitation_id: SpawnInvitationId,
    pub body_id: BodyId,
    pub host_id: HostId,
    pub boot_id: BootId,
    pub nonce: [u8; 32],
    pub signature: [u8; ADMISSION_SIGNATURE_BYTES],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct InvitationRecord {
    pub(super) invitation_id: SpawnInvitationId,
    pub(super) verifying_key: [u8; 32],
    pub(super) nonce: [u8; 32],
    pub(super) issued_at_millis: u64,
    pub(super) expires_at_millis: u64,
    pub(super) used: bool,
    pub(super) attempts: u8,
}

impl AdmissionManager {
    /// Compare a reviewed invitation to the original issuer's unconsumed
    /// record. Admission still verifies the signed, current offer separately.
    pub fn recognizes_invitation(
        &self,
        claim: &SpawnInvitationClaim,
        key: [u8; 32],
        now: u64,
    ) -> bool {
        claim.body_id == self.body_id
            && self.invitations.iter().any(|r| {
                r.invitation_id == claim.invitation_id
                    && r.nonce == claim.nonce
                    && r.verifying_key == key
                    && r.expires_at_millis == claim.expires_at_millis
                    && r.issued_at_millis <= now
                    && now < r.expires_at_millis
                    && !r.used
                    && r.attempts < MAX_ADMISSION_ATTEMPTS
            })
    }

    pub fn issue_spawn_invitation(
        &mut self,
        secret: SpawnInvitationSecret,
        nonce: [u8; 32],
        now_millis: u64,
        expires_at_millis: u64,
    ) -> Result<SpawnInvitation, AdmissionRefusal> {
        self.validate_expiry_with_max(
            nonce,
            now_millis,
            expires_at_millis,
            MAX_SPAWN_INVITATION_TTL_MILLIS,
        )?;
        // The bound covers live invitations, including consumed records whose
        // replay classification is still current. Expired records grant nothing
        // and must not permanently occupy the finite issuance store.
        if self
            .invitations
            .iter()
            .filter(|record| record.expires_at_millis > now_millis)
            .count()
            >= MAX_SPAWN_INVITATIONS
        {
            return Err(AdmissionRefusal::InvitationCapacityExhausted);
        }
        let next_sequence = self
            .next_invitation_sequence
            .checked_add(1)
            .ok_or(AdmissionRefusal::InvitationSequenceExhausted)?;
        let verifying_key = SigningKey::from_bytes(&secret.0).verifying_key().to_bytes();
        let nonce_identity = invitation_nonce_identity(&nonce);
        // Separate the new monotonic sequence from the earlier clock/Vec-length
        // scheme. A retained manager can resume with its existing records; no
        // retired identity returns after slot reuse or a wall-clock rollback.
        let invitation_id = SpawnInvitationId::bound(bind_identity(
            "spawn-invitation-v2",
            &[self.body_id.as_str(), &nonce_identity],
            self.next_invitation_sequence,
        ));
        // Commit retirement only after all refusal checks. Receipts and Part
        // continuity keys have independent custody and are never pruned here.
        self.invitations
            .retain(|record| record.expires_at_millis > now_millis);
        self.next_invitation_sequence = next_sequence;
        self.invitations.push(InvitationRecord {
            invitation_id: invitation_id.clone(),
            verifying_key,
            nonce,
            issued_at_millis: now_millis,
            expires_at_millis,
            used: false,
            attempts: 0,
        });
        Ok(SpawnInvitation {
            invitation_id,
            body_id: self.body_id.clone(),
            nonce,
            issued_at_millis: now_millis,
            expires_at_millis,
            secret,
        })
    }

    pub fn complete_spawn(
        &mut self,
        membership: &mut BodyMembership,
        advertisement: &HostAdvertisement,
        proof: &SpawnAdmissionProof,
        now_millis: u64,
        signs: AdmissionSigns,
    ) -> Result<MembershipCredential, AdmissionRefusal> {
        let index = self
            .invitations
            .iter()
            .position(|invitation| invitation.invitation_id == proof.invitation_id)
            .ok_or(AdmissionRefusal::UnknownInvitation)?;
        let invitation = self.invitations[index].clone();
        if invitation.used {
            return Err(AdmissionRefusal::Replay);
        }
        if invitation.attempts >= MAX_ADMISSION_ATTEMPTS {
            return Err(AdmissionRefusal::AttemptsExhausted);
        }
        if proof.body_id != self.body_id {
            return Err(AdmissionRefusal::WrongBody);
        }
        if proof.host_id != advertisement.host_id {
            return Err(AdmissionRefusal::WrongHost);
        }
        if proof.boot_id != advertisement.boot_id {
            return Err(AdmissionRefusal::StaleBoot);
        }
        if proof.nonce != invitation.nonce {
            return Err(AdmissionRefusal::StaleNonce);
        }
        if now_millis >= invitation.expires_at_millis {
            return Err(AdmissionRefusal::Expired);
        }
        let transcript = admission_transcript(
            "spawn-invitation-v1",
            &self.body_id,
            invitation.invitation_id.as_str(),
            advertisement.host_id.as_str(),
            advertisement.boot_id.as_str(),
            advertisement.offer_generation,
            &invitation.nonce,
            invitation.expires_at_millis,
        );
        verify_signature(invitation.verifying_key, &transcript, proof.signature).map_err(
            |refusal| {
                self.invitations[index].attempts =
                    self.invitations[index].attempts.saturating_add(1);
                if self.invitations[index].attempts >= MAX_ADMISSION_ATTEMPTS {
                    AdmissionRefusal::AttemptsExhausted
                } else {
                    refusal
                }
            },
        )?;
        if self.receipts.len() == MAX_ADMISSION_RECEIPTS {
            return Err(AdmissionRefusal::ReceiptCapacityExhausted);
        }
        self.ensure_continuity_capacity()?;
        let admission_id = AdmissionId::bound(bind_identity(
            "spawn-admission",
            &[
                self.body_id.as_str(),
                invitation.invitation_id.as_str(),
                advertisement.host_id.as_str(),
                advertisement.boot_id.as_str(),
            ],
            now_millis,
        ));
        let mut next_membership = membership.clone();
        let credential = self.attach(
            &mut next_membership,
            advertisement,
            now_millis,
            &admission_id,
            &signs,
        )?;
        self.retain_receipt(admission_id, credential.clone(), None)?;
        self.retain_continuity_key(
            credential.part_id.clone(),
            credential.host_id.clone(),
            invitation.verifying_key,
        );
        self.invitations[index].used = true;
        *membership = next_membership;
        Ok(credential)
    }
}

// Public nonce material only; one fixed-size preparation allocation.
fn invitation_nonce_identity(nonce: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut identity = String::with_capacity(64);
    for byte in nonce {
        identity.push(char::from(HEX[usize::from(byte >> 4)]));
        identity.push(char::from(HEX[usize::from(byte & 15)]));
    }
    identity
}
