//! Read-only attribution of one currently attached member to its retained key.
//! No return admission, membership change, challenge or Line is issued here.
use super::{AdmissionManager, AdmissionRefusal, MembershipCredential};
use crate::{BodyId, BodyMembership, FederationPeer, MembershipRefusal, PartId};
use conduit_core::HostAdvertisement;

/// Owner-local evidence, constructible only from the admission manager's stored
/// continuity key and the exact current Part observation. Deliberately neither
/// deserializable nor a capability/Line grant. Public peer facts remain descriptive.
pub struct CurrentMemberContinuity {
    body_id: BodyId,
    part_id: PartId,
    peer: FederationPeer,
}
impl CurrentMemberContinuity {
    pub fn body_id(&self) -> &BodyId {
        &self.body_id
    }
    pub fn part_id(&self) -> &PartId {
        &self.part_id
    }
    pub fn peer(&self) -> &FederationPeer {
        &self.peer
    }
}
impl AdmissionManager {
    /// Resolve the peer key from retained admission custody, never from a
    /// received key claim. This is intentionally separate from offline return.
    pub fn current_member_continuity(
        &self,
        membership: &BodyMembership,
        part_id: &PartId,
        advertisement: &HostAdvertisement,
    ) -> Result<CurrentMemberContinuity, AdmissionRefusal> {
        let current = self.attachment(membership, part_id)?;
        if current.host_id != advertisement.host_id {
            return Err(AdmissionRefusal::WrongHost);
        }
        if current.boot_id != advertisement.boot_id {
            return Err(AdmissionRefusal::StaleBoot);
        }
        if current.offer_generation != advertisement.offer_generation {
            return Err(AdmissionRefusal::StaleOfferGeneration);
        }
        let verifying_key = self.retained_member_key(part_id, current)?;
        Ok(CurrentMemberContinuity {
            body_id: self.body_id.clone(),
            part_id: part_id.clone(),
            peer: FederationPeer {
                host_id: current.host_id.clone(),
                boot_id: current.boot_id.clone(),
                offer_generation: current.offer_generation,
                verifying_key,
            },
        })
    }

    /// Public fingerprint of the key held against the latest still-attached
    /// admission. This is historical owner evidence, never a liveness check.
    pub fn current_member_fingerprint(
        &self,
        membership: &BodyMembership,
        part_id: &PartId,
    ) -> Result<
        (
            &MembershipCredential,
            conduit_core::OfferGeneration,
            [u8; 32],
        ),
        AdmissionRefusal,
    > {
        use sha2::{Digest, Sha256};

        let current = self.attachment(membership, part_id)?;
        let receipt = self
            .receipts
            .iter()
            .rfind(|r| &r.credential.part_id == part_id)
            .ok_or(AdmissionRefusal::InvalidProof)?;
        let credential = &receipt.credential;
        if credential.body_id != self.body_id {
            return Err(AdmissionRefusal::WrongBody);
        }
        if credential.host_id != current.host_id {
            return Err(AdmissionRefusal::WrongHost);
        }
        if credential.boot_id != current.boot_id {
            return Err(AdmissionRefusal::StaleBoot);
        }
        if current.offer_generation.0 == 0 {
            return Err(AdmissionRefusal::StaleOfferGeneration);
        }
        let key = self.retained_member_key(part_id, current)?;
        Ok((
            credential,
            current.offer_generation,
            Sha256::digest(key).into(),
        ))
    }

    fn attachment<'a>(
        &self,
        membership: &'a BodyMembership,
        part_id: &PartId,
    ) -> Result<&'a crate::AuthenticatedHostObservation, AdmissionRefusal> {
        if membership.body_id != self.body_id {
            return Err(AdmissionRefusal::WrongBody);
        }
        let mut parts = membership
            .parts
            .iter()
            .filter(|part| &part.part_id == part_id);
        let part = parts
            .next()
            .ok_or(AdmissionRefusal::Membership(MembershipRefusal::UnknownPart))?;
        if parts.next().is_some() || !part.is_present() {
            return Err(AdmissionRefusal::CandidateNotEligible);
        }
        part.current
            .as_ref()
            .ok_or(AdmissionRefusal::CandidateNotEligible)
    }

    fn retained_member_key(
        &self,
        part_id: &PartId,
        current: &crate::AuthenticatedHostObservation,
    ) -> Result<[u8; 32], AdmissionRefusal> {
        self.retained_key_for_host(part_id, &current.host_id)
    }

    /// Historical comparison for retirement only. Does not establish presence,
    /// authorize Return, or supply a peer for a Line.
    pub fn retirement_fingerprint(
        &self,
        credential: &MembershipCredential,
    ) -> Result<[u8; 32], AdmissionRefusal> {
        use sha2::{Digest, Sha256};
        if credential.body_id != self.body_id
            || self
                .receipts
                .iter()
                .rfind(|r| r.credential.part_id == credential.part_id)
                .is_none_or(|r| r.credential != *credential)
            || self.receipts.iter().any(|r| {
                r.credential.host_id == credential.host_id
                    && r.credential.part_id != credential.part_id
            })
        {
            return Err(AdmissionRefusal::InvalidProof);
        }
        Ok(
            Sha256::digest(self.retained_key_for_host(&credential.part_id, &credential.host_id)?)
                .into(),
        )
    }

    fn retained_key_for_host(
        &self,
        part_id: &PartId,
        host: &conduit_core::HostId,
    ) -> Result<[u8; 32], AdmissionRefusal> {
        let mut keys = self
            .continuity_keys
            .iter()
            .filter(|key| &key.part_id == part_id);
        let key = keys.next().ok_or(AdmissionRefusal::InvalidProof)?;
        if keys.next().is_some() {
            return Err(AdmissionRefusal::InvalidProof);
        }
        if &key.host_id != host {
            return Err(AdmissionRefusal::WrongHost);
        }
        Ok(key.verifying_key)
    }
}

#[cfg(feature = "member-return-images")]
#[path = "member_return_images.rs"]
mod member_return_images;
