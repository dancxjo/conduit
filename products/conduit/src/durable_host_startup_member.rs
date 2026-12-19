//! Original joined custody and typed member startup authentication.
use super::*;
/// Read the independently selected owner pin, matched to original joined custody.
pub(crate) fn current_joined_owner_pin(
    state_dir: &Path,
) -> Result<conduit_body::FederationPeer, String> {
    membership::selected_owner_pin(state_dir)
}

/// Read the original retained membership without issuing or replacing it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn export_member_contact(
    state: &Path,
    credential: &Path,
    bind: std::net::SocketAddr,
    url: &str,
    certificate: &Path,
    key: &Path,
    authorize: bool,
) -> Result<(), String> {
    membership::export_member_contact(state, credential, bind, url, certificate, key, authorize)
}
pub(crate) fn install_member_contact(
    state: &Path,
    descriptor: &Path,
    authorize: bool,
) -> Result<(), String> {
    membership::install_member_contact(state, descriptor, authorize)
}

pub(crate) fn current_joined_credential(
    state_dir: &Path,
) -> Result<conduit_body::MembershipCredential, String> {
    let installation = read_installation(&state_dir.join("installation.json"))?;
    membership::load_joined_credential(state_dir, &installation)
}

/// Reuse only deterministic IMAGE checks for identical installation bytes.
pub(crate) fn current_joined_drive_custody(
    state: &Path,
    checked_image: &mut Option<[u8; 32]>,
) -> Result<
    (
        conduit_body::MembershipCredential,
        conduit_body::FederationPeer,
    ),
    String,
> {
    let installation = installation_read::read_installation_for_member_drive(
        &state.join("installation.json"),
        checked_image,
    )?;
    let (credential, contact) =
        membership::selected_custody_for_installation(state, &installation)?;
    Ok((credential, contact.owner))
}

/// Credential and pinned owner verified together for one startup command.
pub(crate) struct JoinedStartupCustody {
    credential: conduit_body::MembershipCredential,
    owner: conduit_body::FederationPeer,
}

impl JoinedStartupCustody {
    pub(crate) fn credential(&self) -> &conduit_body::MembershipCredential {
        &self.credential
    }

    pub(crate) fn owner(&self) -> &conduit_body::FederationPeer {
        &self.owner
    }

    pub(crate) fn sign_challenge(
        &self,
        state: &Path,
        actual: &conduit_core::HostAdvertisement,
        challenge: &conduit_std_host::body_execution::StartupOwnerChallenge,
        now: u64,
    ) -> Result<[u8; 64], String> {
        challenge.validate(&self.owner, now)?;
        if challenge.body_id != self.credential.body_id
            || challenge.part_id != self.credential.part_id
            || challenge.credential_id != self.credential.credential_id
        {
            return Err("startup challenge differs from original member scope".into());
        }
        let federation = &challenge.federation;
        let context = membership::MemberCarrierSigningContext {
            receiver: &self.owner,
            session: &federation.session_id,
            line: &federation.line_id,
            security: federation.line_security,
            maximum_frames: federation.maximum_frames,
            maximum_millis: 30_000,
        };
        membership::sign_member_carrier_with_checked_scope(
            state,
            &self.credential,
            actual,
            &context,
            federation,
            now,
        )
    }
}

pub(crate) fn current_joined_startup_custody(state: &Path) -> Result<JoinedStartupCustody, String> {
    let installation = read_installation(&state.join("installation.json"))?;
    let (credential, contact) =
        membership::selected_custody_for_installation(state, &installation)?;
    Ok(JoinedStartupCustody {
        credential,
        owner: contact.owner,
    })
}
