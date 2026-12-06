//! Restore a locally selected Mask cache before the joined Host publishes its Boot.
use super::*;
use crate::durable_host::{owner_lock, Installation};
use conduit_std_host::selected_native_mask::{
    NativeMaskImageData, NativeMaskImageInitialization, NATIVE_MASK_IMAGE_PREPARATION_BYTES,
    NATIVE_MASK_IMAGE_RETAINED_BYTES,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const FILE: &str = "ambient-policy.json";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct MaskCacheSelection {
    schema: String,
    host_id: String,
    configuration_id: String,
    release_bundle_sha256: String,
    body_id: conduit_body::BodyId,
    role: String,
    manifest: PathBuf,
    manifest_sha256: [u8; 32],
}

pub(super) fn retained(
    state_dir: &Path,
    installation: &Installation,
) -> Result<Option<NativeMaskImageInitialization>, String> {
    let path = state_dir.join(FILE);
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("native Mask cache policy metadata: {error}")),
        Ok(metadata) if !metadata.is_file() => {
            return Err("native Mask cache policy is not a regular file".into());
        }
        Ok(_) => (),
    }
    let selection = read_policy(&path)?;
    validate(&selection, installation)?;
    // SAFETY: retained local installation policy selects the immutable manifest
    // independently of a received Face. The loader's original reservation
    // covers its bounded temporary and retained pixel owners.
    unsafe {
        NativeMaskImageInitialization::root_authorized(
            selection.body_id,
            NATIVE_MASK_IMAGE_PREPARATION_BYTES,
            NATIVE_MASK_IMAGE_RETAINED_BYTES,
            move || NativeMaskImageData::load_cache(&selection.manifest, selection.manifest_sha256),
        )
    }
    .map(Some)
}

fn read_policy(path: &Path) -> Result<MaskCacheSelection, String> {
    serde_json::from_slice(&bounded_read(path, 16 * 1024)?)
        .map_err(|error| format!("native Mask cache policy: {error}"))
}

fn validate(selection: &MaskCacheSelection, installation: &Installation) -> Result<(), String> {
    let selected = installation
        .selected_host_configuration
        .as_ref()
        .ok_or("native Mask cache requires a selected checked IMAGE")?;
    let body = installation
        .joined_body_state
        .as_ref()
        .ok_or("native Mask cache requires a retained joined Body")?;
    if selection.schema != "conduit.install/ambient-policy@1"
        || selection.role != "mask"
        || selection.host_id != installation.host_id
        || selection.configuration_id != selected.configuration_id()
        || selection.release_bundle_sha256 != installation.release_bundle_sha256
        || selection.body_id.as_str() != body.body_id.as_str()
        || !selection.manifest.is_absolute()
        || selection.manifest.as_os_str().len() > 2048
        || selection.manifest_sha256 == [0; 32]
        || selected.host_image().is_none()
    {
        return Err(
            "native Mask cache policy differs from installed Host, Body, release or IMAGE".into(),
        );
    }
    let picture_frame =
        conduit_workspace_make::CheckedNativeMaskInitialization::from_configuration(
            &selected.checked()?,
        )?
        .picture_frame();
    if !picture_frame {
        return Err("native Mask cache requires a checked Picture Frame selection".into());
    }
    Ok(())
}

pub(in crate::durable_host) fn configure(
    state_dir: &Path,
    policy: Option<&Path>,
    clear: bool,
) -> Result<(), String> {
    let _host = owner_lock::acquire(state_dir)?;
    let _body = owner_lock::body(state_dir)?;
    let installation = read_installation(&state_dir.join("installation.json"))?;
    let retained = state_dir.join(FILE);
    match (policy, clear) {
        (Some(policy), false) => {
            let selection = read_policy(policy)?;
            validate(&selection, &installation)?;
            NativeMaskImageData::load_cache(&selection.manifest, selection.manifest_sha256)?;
            write_json_atomic(&retained, &selection)
        }
        (None, true) => match fs::remove_file(retained) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!("remove native Mask cache policy: {error}")),
        },
        _ => Err("choose a native Mask cache policy or clear the selection".into()),
    }
}
