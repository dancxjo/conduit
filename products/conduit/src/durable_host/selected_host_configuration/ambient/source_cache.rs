//! Exact retained Source photo selection. Reading policy here opens no photo data.
use super::*;
use crate::durable_host::Installation;
use serde::Deserialize;
use std::{
    io::Read,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

const POLICY_MAXIMUM_BYTES: u64 = 16 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    schema: String,
    host_id: String,
    configuration_id: String,
    release_bundle_sha256: String,
    body_id: conduit_body::BodyId,
    role: String,
    manifest: PathBuf,
    manifest_sha256: [u8; 32],
}

pub(in crate::durable_host) struct RetainedSourceCache {
    manifest: PathBuf,
    manifest_sha256: [u8; 32],
}

impl RetainedSourceCache {
    pub(super) fn load(self) -> Result<WallpaperPreparation, String> {
        let deck = conduit_std_host::ambient_wallpaper::cache::load_deck(
            &self.manifest,
            self.manifest_sha256,
        )?;
        Ok(WallpaperPreparation::Ready(Box::new(deck)))
    }
}

/// Read the retained policy only for an IMAGE that actually selects retained photos.
/// A stale or missing policy refuses Boot before publishing an Ambient offer.
pub(in crate::durable_host) fn retained_source_cache(
    state_dir: &Path,
    installation: &Installation,
    checked: &CheckedHostConfiguration,
) -> Result<Option<RetainedSourceCache>, String> {
    if !selected(checked)
        || CheckedAmbientHomeSource::from_configuration(checked)?.photo_source
            != AmbientPhotoSource::RetainedCache
    {
        return Ok(None);
    }
    let body = installation
        .body_state
        .as_ref()
        .ok_or("Ambient source cache requires the retained owner Body")?;
    let selected = installation
        .selected_host_configuration
        .as_ref()
        .ok_or("Ambient source cache requires the retained checked IMAGE")?;
    if selected.host_image().is_none() || selected.configuration_id != checked.configuration_id() {
        return Err("Ambient source cache differs from the retained checked IMAGE".into());
    }
    let policy = read_policy(&state_dir.join("ambient-policy.json"))?;
    if policy.schema != "conduit.install/ambient-policy@1"
        || policy.role != "source"
        || policy.host_id != installation.host_id
        || policy.configuration_id != checked.configuration_id()
        || policy.release_bundle_sha256 != installation.release_bundle_sha256
        || policy.body_id.as_str() != body.body_id.as_str()
        || !policy.manifest.is_absolute()
        || policy.manifest.as_os_str().len() > 2048
        || policy.manifest_sha256 == [0; 32]
    {
        return Err(
            "Ambient source cache policy differs from installed Host, Body, release or IMAGE"
                .into(),
        );
    }
    Ok(Some(RetainedSourceCache {
        manifest: policy.manifest,
        manifest_sha256: policy.manifest_sha256,
    }))
}

fn read_policy(path: &Path) -> Result<Selection, String> {
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|error| format!("Ambient source cache policy: {error}"))?;
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    if !metadata.is_file() || metadata.len() > POLICY_MAXIMUM_BYTES {
        return Err("Ambient source cache policy requires a bounded regular file".into());
    }
    let mut bytes = Vec::new();
    file.take(POLICY_MAXIMUM_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Ambient source cache policy read: {error}"))?;
    if bytes.len() as u64 > POLICY_MAXIMUM_BYTES {
        return Err("Ambient source cache policy exceeded its bound".into());
    }
    serde_json::from_slice(&bytes).map_err(|error| format!("Ambient source cache policy: {error}"))
}
