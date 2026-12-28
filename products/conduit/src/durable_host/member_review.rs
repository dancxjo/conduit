//! Compare the member's public installed-status projection with owner custody.
//! Neither document constitutes a liveness proof, grant or Return challenge.
pub(crate) mod release;
pub(crate) mod stop;
use super::{bounded_read, digest, valid_digest};
use conduit_body::{BodyId, MembershipCredential, PartId};
use conduit_core::{BootId, HostId, OfferGeneration};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Status {
    schema: String,
    body_id: BodyId,
    pub(crate) part_id: PartId,
    membership_credential_sha256: String,
    host_id: HostId,
    boot_id: Option<BootId>,
    offer_generation: Option<OfferGeneration>,
    presence: String,
    membership: String,
    plan_created: bool,
    play_created: bool,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Projection {
    schema: String,
    body_id: BodyId,
    part_id: PartId,
    host_id: HostId,
    admitted_boot_id: BootId,
    admitted_offer_generation: OfferGeneration,
    membership_revision: u64,
    member_key_sha256: String,
    credential_sha256: String,
}

impl Projection {
    pub(crate) fn from_admission(
        credential: &MembershipCredential,
        generation: OfferGeneration,
        revision: u64,
        fingerprint: [u8; 32],
    ) -> Result<Self, String> {
        use std::fmt::Write;
        let mut member_key_sha256 = String::from("sha256:");
        for byte in fingerprint {
            write!(&mut member_key_sha256, "{byte:02x}")
                .map_err(|_| "encode member fingerprint")?;
        }
        // Exactly the member installer and Return writer's retained representation.
        let bytes =
            serde_json::to_vec_pretty(credential).map_err(|_| "encode retained credential")?;
        Ok(Self {
            schema: "conduit.install/current-member-review@1".into(),
            body_id: credential.body_id.clone(),
            part_id: credential.part_id.clone(),
            host_id: credential.host_id.clone(),
            admitted_boot_id: credential.boot_id.clone(),
            admitted_offer_generation: generation,
            membership_revision: revision,
            member_key_sha256,
            credential_sha256: digest(&bytes),
        })
    }

    pub(crate) fn check(&self, status: &Status) -> Result<(), String> {
        let observation_matches = match status.presence.as_str() {
            "current" => {
                status.boot_id.as_ref() == Some(&self.admitted_boot_id)
                    && status.offer_generation == Some(self.admitted_offer_generation)
            }
            "admitted-offline" => status.boot_id.is_none() && status.offer_generation.is_none(),
            _ => false,
        };
        if self.schema != "conduit.install/current-member-review@1"
            || status.schema != "conduit.body/installed-status@1"
            || status.membership != "admitted"
            || status.plan_created
            || status.play_created
            || !observation_matches
            || self.admitted_offer_generation.0 == 0
            || !valid_digest(&self.member_key_sha256)
            || self.body_id != status.body_id
            || self.part_id != status.part_id
            || self.host_id != status.host_id
            || self.credential_sha256 != status.membership_credential_sha256
        {
            return Err("member-review-scope-mismatch".into());
        }
        Ok(())
    }
}

pub(super) fn run(state: &Path, member_status: &Path) -> Result<(), String> {
    let status: Status = serde_json::from_slice(&bounded_read(member_status, 16 * 1024)?)
        .map_err(|_| "invalid installed member status")?;
    let review = crate::durable_host_control::review_member(state, status)?;
    println!(
        "{}",
        serde_json::to_string(&review).map_err(|_| "encode member review")?
    );
    Ok(())
}
