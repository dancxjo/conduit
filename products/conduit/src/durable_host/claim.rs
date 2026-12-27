//! Serialize the short durable transitions shared by Birth, invitation, and
//! release. The long-lived service owns the other two installation locks.
use super::{owner_lock, read_installation, Installation};
use std::{fs, path::Path};

fn pending(root: &Path) -> Result<bool, String> {
    for file in [
        "body/pending-join.json",
        "body/owner-transaction.json",
        "body/admission-transaction.json",
    ] {
        match fs::symlink_metadata(root.join(file)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            _ => return Ok(true),
        }
    }
    Ok(false)
}

#[cfg(target_os = "linux")]
fn allowed(root: &Path, installed: &Installation, body: Option<&str>) -> Result<bool, String> {
    Ok(super::member_review::release::destination(root, installed)?
        .is_none_or(|next| Some(next.as_str()) == body))
}
#[cfg(not(target_os = "linux"))]
fn allowed(_: &Path, _: &Installation, _: Option<&str>) -> Result<bool, String> {
    Ok(true)
}

pub(super) fn birth_open(root: &Path, installed: &Installation) -> Result<bool, String> {
    Ok(!pending(root)? && allowed(root, installed, None)?)
}
pub(crate) fn birth(root: &Path) -> Result<owner_lock::OwnershipLock, String> {
    let guard = owner_lock::claim(root)?;
    check_birth(root)?;
    Ok(guard)
}
pub(crate) fn check_birth(root: &Path) -> Result<(), String> {
    let installed = read_installation(&root.join("installation.json"))?;
    if !birth_open(root, &installed)? || installed.joined_body_state.is_some() {
        return Err("Host reserved for explicit Join".into());
    }
    Ok(())
}

pub(super) fn require_destination(
    root: &Path,
    installed: &Installation,
    body: &str,
) -> Result<(), String> {
    if !allowed(root, installed, Some(body))? {
        return Err("invitation differs from authorized next Body".into());
    }
    Ok(())
}

pub(super) fn reserve(root: &Path, body: &str) -> Result<owner_lock::OwnershipLock, String> {
    let guard = owner_lock::claim(root)?;
    let installed = read_installation(&root.join("installation.json"))?;
    if installed.body_state.is_some() || installed.joined_body_state.is_some() {
        return Err("this installed host already owns or has joined a body".into());
    }
    if pending(root)? {
        return Err("Host admission pending; resolve the original request".into());
    }
    require_destination(root, &installed, body)?;
    Ok(guard)
}

/// Reserve the real installed selector before returning any signed rendezvous
/// proof. An uncertain admission leaves the same exclusive pending request.
pub(crate) fn rendezvous(
    root: &Path,
    claim: conduit_body::SpawnInvitationClaim,
    secret: [u8; 32],
    actual: conduit_core::HostAdvertisement,
) -> Result<Vec<u8>, String> {
    let _guard = reserve(root, claim.body_id.as_str())?;
    let installation = read_installation(&root.join("installation.json"))?;
    if installation.host_id != actual.host_id.as_str() {
        return Err("foreign Host selector".into());
    }
    let invitation = conduit_body::PortableInvitation {
        schema: conduit_body::INVITATION_SCHEMA.into(),
        claim,
        secret,
        rendezvous: None,
    };
    Ok(super::invitation::sign_reserved(invitation, root, actual)?.signature)
}
