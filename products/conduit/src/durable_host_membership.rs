//! Durable completion and observation of an admitted body membership.

use super::invitation::{PendingBodyJoin, PortableAdmissionReceipt};
use super::{
    bounded_read, digest, observe_current_runtime, read_installation, restrict_directory,
    write_json_atomic, Installation, RuntimeStatus, MAXIMUM_BODY_ADMISSION_BYTES, RUNTIME_SCHEMA,
};
use conduit_body::MembershipCredential;
use conduit_core::HostAdvertisement;
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

#[path = "durable_host_membership/continuity_key.rs"]
mod continuity_key;
#[cfg(target_os = "linux")]
pub(super) use continuity_key::check_member_key;
#[cfg(unix)]
pub(super) use continuity_key::owner::load_or_create_owner_key;
#[cfg(all(test, unix))]
pub(super) use continuity_key::recording::residence::RecordingRecovery;
#[cfg(any(target_os = "linux", all(test, unix)))]
pub(super) use continuity_key::recording::residence::RecordingResidence;
#[cfg(any(target_os = "linux", test))]
pub(super) use continuity_key::recording::{sign_pending_recording, PendingProducerChallenge};
#[cfg(all(test, target_os = "linux"))]
pub(super) use continuity_key::tests::returning_fixture;
#[cfg(test)]
pub(super) use continuity_key::tests::{
    complete as complete_fixture_join, fixture as producer_fixture,
};
pub(super) use continuity_key::{sign_member_carrier_challenge, MemberCarrierSigningContext};
#[path = "durable_host_membership/owner_pin.rs"]
mod owner_pin;
#[cfg(unix)]
pub(super) use owner_pin::prepare_member_contact;
#[cfg(all(target_os = "linux", feature = "native-display"))]
pub(super) use owner_pin::selected_contact as selected_member_contact;
pub(super) use owner_pin::{
    export_member_contact, install_member_contact, selected_contact_for_credential,
    selected_owner as selected_owner_pin, MemberContact,
};
#[path = "durable_host_membership/returned.rs"]
mod returned;
pub(super) use returned::{load_joined_credential, retain_returned_membership};

pub(super) fn sign_return_challenge(
    state: &Path,
    credential: &MembershipCredential,
    actual: &HostAdvertisement,
    challenge: &conduit_body::PartReturnChallenge,
    now: u64,
) -> Result<conduit_body::PartReturnProof, String> {
    continuity_key::sign_return_challenge(state, credential, actual, challenge, now)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct JoinedBodyBinding {
    pub(super) body_id: String,
    pub(super) part_id: String,
    pub(super) credential_sha256: String,
    pub(super) credential_path: String,
}

pub(crate) fn complete_body_join(
    receipt_path: &Path,
    state_dir: &Path,
    authorize_membership: bool,
) -> Result<(), String> {
    let receipt: PortableAdmissionReceipt =
        serde_json::from_slice(&bounded_read(receipt_path, MAXIMUM_BODY_ADMISSION_BYTES)?)
            .map_err(|error| format!("Body admission receipt: {error}"))?;
    complete_body_join_document(receipt.clone(), state_dir, authorize_membership)?;
    println!(
        "{}",
        serde_json::to_string(&receipt)
            .map_err(|error| format!("encode retained admission receipt: {error}"))?
    );
    Ok(())
}

pub(super) fn complete_body_join_document(
    receipt: PortableAdmissionReceipt,
    state_dir: &Path,
    authorize_membership: bool,
) -> Result<(), String> {
    if !authorize_membership {
        return Err("retaining admitted body membership requires --authorize-membership".into());
    }
    let install_path = state_dir.join("installation.json");
    let mut installation = read_installation(&install_path)?;
    if installation.body_state.is_some() || installation.joined_body_state.is_some() {
        return Err("this installed host already has current body state".into());
    }
    let pending_path = state_dir.join("body/pending-join.json");
    let pending: PendingBodyJoin =
        serde_json::from_slice(&bounded_read(&pending_path, MAXIMUM_BODY_ADMISSION_BYTES)?)
            .map_err(|error| format!("pending Body join: {error}"))?;
    if pending.schema != "conduit.body/pending-join@1" {
        return Err("pending Body join has an unsupported schema".into());
    }
    let request = &pending.request;
    receipt
        .validate_against(request)
        .map_err(|error| error.to_string())?;
    if receipt.credential.host_id.as_str() != installation.host_id {
        return Err(
            "Body admission receipt lost its exact pending join identity or claims effects".into(),
        );
    }
    continuity_key::retain(
        state_dir,
        &pending,
        &receipt.credential,
        &receipt.host_advertisement,
    )?;
    persist_joined_membership(state_dir, &mut installation, &receipt.credential)?;
    fs::remove_file(&pending_path)
        .map_err(|error| format!("consume pending Body join: {error}"))?;
    Ok(())
}

pub(crate) fn retain_rendezvous_membership(
    state_dir: &Path,
    credential: &MembershipCredential,
    expected_body_id: &str,
    expected_advertisement: &HostAdvertisement,
) -> Result<(), String> {
    let mut installation = read_installation(&state_dir.join("installation.json"))?;
    if installation.body_state.is_some() || installation.joined_body_state.is_some() {
        return Err("this installed host already has current body state".into());
    }
    if credential.body_id.as_str() != expected_body_id
        || credential.host_id != expected_advertisement.host_id
        || credential.boot_id != expected_advertisement.boot_id
        || credential.host_id.as_str() != installation.host_id
    {
        return Err(
            "rendezvous admission receipt lost its exact body, Host, or Boot identity".into(),
        );
    }
    let pending_path = state_dir.join("body/pending-join.json");
    match fs::symlink_metadata(&pending_path) {
        Ok(metadata) if metadata.file_type().is_file() => {
            let mut bytes = bounded_read(&pending_path, MAXIMUM_BODY_ADMISSION_BYTES)?;
            let decoded = serde_json::from_slice::<PendingBodyJoin>(&bytes);
            bytes.fill(0);
            let pending = decoded.map_err(|_| "invalid pending rendezvous continuity request")?;
            continuity_key::retain(state_dir, &pending, credential, expected_advertisement)?;
        }
        Ok(_) => return Err("pending rendezvous continuity request is not a regular file".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            // Legacy rendezvous without the exact original pending proof cannot
            // manufacture continuity custody from a public credential.
        }
        Err(_) => return Err("inspect pending rendezvous continuity request failed".into()),
    }
    persist_joined_membership(state_dir, &mut installation, credential)
}

fn persist_joined_membership(
    state_dir: &Path,
    installation: &mut Installation,
    credential: &MembershipCredential,
) -> Result<(), String> {
    let body_dir = state_dir.join("body");
    fs::create_dir_all(&body_dir)
        .map_err(|error| format!("create Body state directory: {error}"))?;
    restrict_directory(&body_dir)?;
    let credential_path = body_dir.join("membership-credential.json");
    let credential_bytes = serde_json::to_vec_pretty(credential)
        .map_err(|error| format!("encode membership credential: {error}"))?;
    write_json_atomic(&credential_path, credential)?;
    installation.joined_body_state = Some(JoinedBodyBinding {
        body_id: credential.body_id.as_str().into(),
        part_id: credential.part_id.as_str().into(),
        credential_sha256: digest(&credential_bytes),
        credential_path: credential_path.display().to_string(),
    });
    let runtime_path = state_dir.join("runtime.json");
    let current_runtime = if runtime_path.exists() {
        let mut runtime: RuntimeStatus =
            serde_json::from_slice(&bounded_read(&runtime_path, 64 * 1024)?)
                .map_err(|error| format!("durable host runtime status: {error}"))?;
        if runtime.schema != RUNTIME_SCHEMA
            || runtime.host_id != installation.host_id
            || runtime.boot_id != credential.boot_id.as_str()
            || runtime.body_id.is_some()
        {
            return Err("current runtime differs from the Boot that was admitted".into());
        }
        runtime.body_id = Some(credential.body_id.as_str().into());
        Some(runtime)
    } else {
        None
    };
    write_json_atomic(&state_dir.join("installation.json"), installation)?;
    if let Some(runtime) = current_runtime {
        write_json_atomic(&runtime_path, &runtime)?;
    }
    Ok(())
}

pub(super) fn status(
    state_dir: &Path,
    installation: &Installation,
    binding: &JoinedBodyBinding,
    json: bool,
) -> Result<(), String> {
    validate(binding, installation)?;
    let runtime = observe_current_runtime(state_dir, installation)?;
    if json {
        println!(
            "{}",
            serde_json::json!({
                "schema": "conduit.body/installed-status@1",
                "body_id": binding.body_id,
                "part_id": binding.part_id,
                "membership_credential_sha256": binding.credential_sha256,
                "host_id": installation.host_id,
                "boot_id": runtime.as_ref().map(|status| status.boot_id.as_str()),
                "offer_generation": runtime.as_ref().map(|status| status.offer_generation),
                "presence": if runtime.is_some() { "current" } else { "admitted-offline" },
                "membership": "admitted",
                "plan_created": false,
                "play_created": false,
            })
        );
    } else {
        println!("Body {}", binding.body_id);
        println!("admitted Part {}", binding.part_id);
        match runtime {
            Some(status) => println!(
                "current host {} boot {} offers generation {}",
                status.host_id, status.boot_id, status.offer_generation
            ),
            None => println!("Host {} is admitted but offline", installation.host_id),
        }
    }
    Ok(())
}

pub(super) fn validate(
    binding: &JoinedBodyBinding,
    installation: &Installation,
) -> Result<(), String> {
    let credential_bytes = bounded_read(Path::new(&binding.credential_path), 64 * 1024)?;
    if binding.body_id.is_empty()
        || binding.part_id.is_empty()
        || digest(&credential_bytes) != binding.credential_sha256
    {
        return Err("retained body membership credential is invalid or stale".into());
    }
    let credential: MembershipCredential = serde_json::from_slice(&credential_bytes)
        .map_err(|error| format!("retained membership credential: {error}"))?;
    if credential.body_id.as_str() != binding.body_id
        || credential.part_id.as_str() != binding.part_id
        || credential.host_id.as_str() != installation.host_id
    {
        return Err("retained membership credential belongs to another body or Host".into());
    }
    Ok(())
}

pub(crate) fn leave_member_from_file(
    state: &Path,
    credential: &Path,
    authorize: bool,
) -> Result<(), String> {
    if !authorize {
        return Err("withdrawing a member requires --authorize-leave".into());
    }
    let credential = serde_json::from_slice(&bounded_read(credential, 64 * 1024)?)
        .map_err(|_| "invalid selected member credential")?;
    crate::durable_host_control::leave_member(state, credential)
}

#[cfg(test)]
pub(crate) use continuity_key::tests::{
    complete as complete_startup_joined_fixture, fixture as startup_joined_fixture,
    Fixture as StartupJoinedFixture,
};
