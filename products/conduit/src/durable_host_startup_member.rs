//! Original joined custody and typed member startup authentication.
use super::*;
/// Sign only the typed, independently pinned original startup encounter.
pub(crate) fn sign_startup_member_challenge(
    state_dir: &Path,
    credential: &conduit_body::MembershipCredential,
    actual: &conduit_core::HostAdvertisement,
    challenge: &conduit_std_host::body_execution::StartupOwnerChallenge,
    now: u64,
) -> Result<[u8; 64], String> {
    let owner = membership::selected_owner_pin(state_dir)?;
    challenge.validate(&owner, now)?;
    if challenge.body_id != credential.body_id
        || challenge.part_id != credential.part_id
        || challenge.credential_id != credential.credential_id
    {
        return Err("startup challenge differs from original member scope".into());
    }
    let federation = &challenge.federation;
    let context = membership::MemberCarrierSigningContext {
        receiver: &owner,
        session: &federation.session_id,
        line: &federation.line_id,
        security: federation.line_security,
        maximum_frames: federation.maximum_frames,
        maximum_millis: 30_000,
    };
    membership::sign_member_carrier_challenge(
        state_dir, credential, actual, &context, federation, now,
    )
}

/// Read the original membership and independent owner pin from one verified installation.
pub(crate) fn current_joined_startup_peers(
    state_dir: &Path,
) -> Result<
    (
        conduit_body::MembershipCredential,
        conduit_body::FederationPeer,
    ),
    String,
> {
    let installation = read_installation(&state_dir.join("installation.json"))?;
    let credential = membership::load_joined_credential(state_dir, &installation)?;
    let owner = membership::selected_contact_for_credential(state_dir, &credential)?.owner;
    Ok((credential, owner))
}

/// Validate current membership and the independent owner pin for an initialized member.
pub(crate) fn current_joined_execution_peers(
    state_dir: &Path,
) -> Result<
    (
        conduit_body::MembershipCredential,
        conduit_body::FederationPeer,
    ),
    String,
> {
    let installation =
        installation_read::read_member_execution(&state_dir.join("installation.json"))?;
    let credential = membership::load_joined_credential(state_dir, &installation)?;
    let owner = membership::selected_contact_for_credential(state_dir, &credential)?.owner;
    Ok((credential, owner))
}
