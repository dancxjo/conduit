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
fn known_owner_publication(root: &Path) -> Result<(), String> {
    // Do not follow a substituted journal. An unreadable or ambiguous entry
    // cannot be evidence that the original publication did not happen.
    match fs::symlink_metadata(root.join("body/owner-transaction.json")) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(crate::durable_host_control::CONTROL_OUTCOME_UNKNOWN.into()),
    }
}
pub(crate) fn check_birth(root: &Path) -> Result<(), String> {
    // A retained owner publication may already have committed Birth. Report
    // uncertainty before the generic admission fence *or* reading a selector
    // that may be between the two durable writes. Never retry that Birth.
    known_owner_publication(root)?;
    let installed = read_installation(&root.join("installation.json")).or_else(|error| {
        known_owner_publication(root)?;
        Err(error)
    })?;
    let open = birth_open(root, &installed).or_else(|error| {
        known_owner_publication(root)?;
        Err(error)
    })?;
    if !open || installed.joined_body_state.is_some() {
        // The unlocked preflight may race with another publication. Preserve
        // its classification on refusal; the actual Birth acquires the claim
        // lock and repeats this entire check before any durable transition.
        known_owner_publication(root)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::durable_host_control::CONTROL_OUTCOME_UNKNOWN;

    #[test]
    fn owner_publication_uncertainty_precedes_generic_join_fence_and_selector_read() {
        let root = std::env::temp_dir().join(super::super::fresh_identity(
            "conduit-birth-claim-test",
            "outcome-precedence",
        ));
        let body = root.join("body");
        fs::create_dir_all(&body).unwrap();
        fs::write(
            root.join("fixture-product"),
            b"fixture only, never executed",
        )
        .unwrap();
        let selector = root.join("installation.json");
        let original = serde_json::to_vec(&serde_json::json!({
            "schema": "conduit.install/durable-host@1",
            "host_id": "host/fixture",
            "release_source_identity": "fixture",
            "release_bundle_sha256": format!("sha256:{}", "a".repeat(64)),
            "product_executable": root.join("fixture-product"),
            "body_state": null,
        }))
        .unwrap();
        fs::write(&selector, &original).unwrap();
        check_birth(&root).unwrap();
        drop(birth(&root).unwrap());

        let join = body.join("pending-join.json");
        let owner = body.join("owner-transaction.json");
        let admission = body.join("admission-transaction.json");
        fs::write(&join, b"fixture pending join").unwrap();
        assert_eq!(
            check_birth(&root).unwrap_err(),
            "Host reserved for explicit Join"
        );
        assert_eq!(
            birth(&root).err().as_deref(),
            Some("Host reserved for explicit Join")
        );

        fs::write(&owner, b"fixture uncertain owner publication").unwrap();
        assert_eq!(check_birth(&root).unwrap_err(), CONTROL_OUTCOME_UNKNOWN);
        assert_eq!(birth(&root).err().as_deref(), Some(CONTROL_OUTCOME_UNKNOWN));
        // An interrupted publication may leave the selector unreadable. The
        // existing journal still forbids retry with the same unknown outcome.
        fs::remove_file(&join).unwrap();
        fs::write(&selector, b"incomplete selector").unwrap();
        assert_eq!(check_birth(&root).unwrap_err(), CONTROL_OUTCOME_UNKNOWN);
        assert_eq!(birth(&root).err().as_deref(), Some(CONTROL_OUTCOME_UNKNOWN));
        assert_eq!(
            fs::read(&owner).unwrap(),
            b"fixture uncertain owner publication"
        );
        assert_eq!(fs::read(&selector).unwrap(), b"incomplete selector");
        fs::remove_file(&owner).unwrap();
        assert_ne!(check_birth(&root).unwrap_err(), CONTROL_OUTCOME_UNKNOWN);

        fs::write(&selector, &original).unwrap();
        fs::write(&admission, b"fixture pending admission").unwrap();
        assert_eq!(
            check_birth(&root).unwrap_err(),
            "Host reserved for explicit Join"
        );
        fs::remove_file(&admission).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(body.join("missing-owner"), &owner).unwrap();
            assert_eq!(check_birth(&root).unwrap_err(), CONTROL_OUTCOME_UNKNOWN);
            fs::remove_file(&owner).unwrap();
        }
        fs::create_dir(&owner).unwrap();
        assert_eq!(check_birth(&root).unwrap_err(), CONTROL_OUTCOME_UNKNOWN);
        fs::remove_dir(&owner).unwrap();
        let guard = owner_lock::claim(&root).unwrap();
        assert!(birth(&root).is_err());
        drop(guard);
        drop(birth(&root).unwrap());
        assert_eq!(fs::read(&selector).unwrap(), original);
        fs::remove_dir_all(root).unwrap();
    }
}
