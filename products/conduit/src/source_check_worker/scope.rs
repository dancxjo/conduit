//! Local Root file selection; an incoming compiler request cannot select a file.
use conduit_body::BodyId;
use conduit_core::HostId;
use conduit_plot::{SourceSnapshotRevision, MAXIMUM_PLOT_SOURCE_BYTES, MAX_CHECK_LABEL_BYTES};
use serde::Deserialize;
use std::{
    fs::{File, OpenOptions},
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

const MAX_POLICY_BYTES: u64 = 256 * 1024;

#[derive(Deserialize)]
struct RetainedSelection {
    host_id: String,
    configuration_id: String,
    release_bundle_sha256: String,
    expected: BodyBinding,
    file: PathBuf,
    snapshot: SourceSnapshotRevision,
    entries: Vec<String>,
    maximum_source_bytes: usize,
    capture_preparation_bytes: usize,
}

// The historical policy also includes pre-adoption biography and one-shot
// records. This preparation uses their Body identity only and executes none.
#[derive(Deserialize)]
struct BodyBinding {
    body_id: BodyId,
}

pub struct SelectedSourceCheckScope {
    pub(super) host_id: HostId,
    pub(super) configuration_id: String,
    pub(super) file: File,
    pub(super) snapshot: SourceSnapshotRevision,
    pub(super) entry: String,
    pub(super) maximum_source_bytes: usize,
    pub(super) capture_preparation_bytes: usize,
}

impl SelectedSourceCheckScope {
    /// Capture the bounded local policy and its independently selected
    /// descriptor. The Source is read and authenticated by funded preparation.
    pub fn read(
        root: &Path,
        host: &HostId,
        body: &str,
        release_bundle_sha256: &str,
        configuration_id: &str,
    ) -> Result<Self, String> {
        let bytes = read_policy(root)?;
        RetainedSelection::decode(&bytes)?.into_scope(
            host,
            body,
            release_bundle_sha256,
            configuration_id,
        )
    }
}

impl RetainedSelection {
    fn decode(bytes: &[u8]) -> Result<Self, String> {
        serde_json::from_slice(bytes).map_err(|e| format!("invalid local Source selection: {e}"))
    }

    fn into_scope(
        self,
        host: &HostId,
        body: &str,
        release_bundle_sha256: &str,
        configuration_id: &str,
    ) -> Result<SelectedSourceCheckScope, String> {
        let selection = self;
        if selection.host_id != host.as_str()
            || selection.expected.body_id.as_str() != body
            || selection.release_bundle_sha256 != release_bundle_sha256
            || selection.configuration_id != configuration_id
        {
            return Err("local Source selection differs from installed Host, Body, release or configuration".into());
        }
        let snapshot = selection.snapshot;
        let valid_digest = |digest: &str| {
            digest.len() == 64
                && digest
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        };
        if !selection.file.is_absolute()
            || !(1..=MAXIMUM_PLOT_SOURCE_BYTES).contains(&selection.maximum_source_bytes)
            || selection.capture_preparation_bytes < selection.maximum_source_bytes
            || snapshot.generation == 0
            || snapshot.owner.is_empty()
            || snapshot.owner.len() > MAX_CHECK_LABEL_BYTES
            || !valid_digest(&snapshot.sha256)
            || !valid_digest(&snapshot.source_document_id)
            || selection.entries.is_empty()
            || selection.entries.len() > conduit_body::MAX_BODY_PLOTS
            || selection
                .entries
                .iter()
                .any(|entry| entry.is_empty() || entry.len() > MAX_CHECK_LABEL_BYTES)
        {
            return Err("local Source selection exceeds its finite preparation scope".into());
        }
        let file = open_selected(&selection.file, false)?;
        Ok(SelectedSourceCheckScope {
            host_id: host.clone(),
            configuration_id: selection.configuration_id,
            file,
            snapshot,
            entry: selection
                .entries
                .into_iter()
                .next()
                .ok_or("missing compiler entry")?,
            maximum_source_bytes: selection.maximum_source_bytes,
            capture_preparation_bytes: selection.capture_preparation_bytes,
        })
    }
}

pub struct SourceCheckPolicyRebind<'a> {
    pub root: &'a Path,
    pub host: &'a HostId,
    pub body: &'a str,
    pub expected_policy_sha256: &'a str,
    pub current_release_bundle_sha256: &'a str,
    pub current_configuration_id: &'a str,
    pub new_release_bundle_sha256: &'a str,
    pub checked: &'a conduit_host_make::CheckedHostConfiguration,
    pub image: &'a conduit_host_make::HostImage,
}

/// Prepare explicit offline renewal of release/configuration pins. Hold both
/// existing ownership locks across this comparison and atomic publication.
/// The caller authenticates the release receipt and verified installed Body.
/// The immutable Source snapshot, descriptor selection and all other fields
/// retain their original meanings; this step publishes or executes nothing.
pub fn prepare_policy_rebind(rebind: SourceCheckPolicyRebind<'_>) -> Result<Vec<u8>, String> {
    use sha2::{Digest, Sha256};
    let bytes = read_policy(rebind.root)?;
    let observed = format!("sha256:{:x}", Sha256::digest(&bytes));
    if rebind.expected_policy_sha256 != observed {
        return Err("local Source policy changed before the requested rebind".into());
    }
    RetainedSelection::decode(&bytes)?.into_scope(
        rebind.host,
        rebind.body,
        rebind.current_release_bundle_sha256,
        rebind.current_configuration_id,
    )?;
    let release_digest = rebind.new_release_bundle_sha256;
    let replacement_configuration = rebind.checked.configuration_id();
    if !release_digest
        .strip_prefix("sha256:")
        .is_some_and(|digest| {
            digest.len() == 64
                && digest
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        })
        || (release_digest == rebind.current_release_bundle_sha256
            && replacement_configuration == rebind.current_configuration_id)
    {
        return Err(
            "Source policy rebind requires valid changed release or configuration pins".into(),
        );
    }
    conduit_host_make::verify_configuration_image(
        rebind.checked,
        rebind.image,
        &conduit_workspace_make::catalog(),
    )?;
    conduit_workspace_make::CheckedSourceCheckInitialization::from_configuration(rebind.checked)?;
    let mut record: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    record["release_bundle_sha256"] = release_digest.into();
    record["configuration_id"] = replacement_configuration.into();
    let candidate = serde_json::to_vec(&record).map_err(|e| e.to_string())?;
    if candidate.len() as u64 > MAX_POLICY_BYTES {
        return Err("rebound local Source policy exceeds its byte bound".into());
    }
    RetainedSelection::decode(&candidate)?.into_scope(
        rebind.host,
        rebind.body,
        release_digest,
        replacement_configuration,
    )?;
    Ok(candidate)
}

fn read_policy(root: &Path) -> Result<Vec<u8>, String> {
    let policy = open_selected(&root.join("source-check-selection.json"), true)?;
    let mut bytes = Vec::new();
    policy
        .take(MAX_POLICY_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("read local Source selection: {e}"))?;
    if bytes.len() as u64 > MAX_POLICY_BYTES {
        return Err("local Source selection exceeds its byte bound".into());
    }
    Ok(bytes)
}

fn open_selected(path: &Path, policy: bool) -> Result<File, String> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|e| format!("open local Source selection: {e}"))?;
    let metadata = file
        .metadata()
        .map_err(|e| format!("stat local Source selection: {e}"))?;
    // SAFETY: geteuid has no inputs or preconditions.
    let owner = unsafe { libc::geteuid() };
    let prohibited_mode = if policy { 0o077 } else { 0o022 };
    if !metadata.is_file() || metadata.uid() != owner || metadata.mode() & prohibited_mode != 0 {
        return Err("local Source selection requires an owner-controlled regular file".into());
    }
    Ok(file)
}
