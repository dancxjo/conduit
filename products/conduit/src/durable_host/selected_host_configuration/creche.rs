//! Verify prior Make inputs for the selected UF2 encounter. The prepared
//! handles alone grant no packaging, device or Body authority.
use conduit_body_make::deployment_runtime_catalog::CRECHE_IMPLEMENTATION;
use conduit_host_make::{
    BaseInitialization, CheckedHostConfiguration, HostImage, HostReleaseBounds,
    ReleaseTargetProfile, SporeOutputKind, VerifiedHostReleaseBytes,
};
use conduit_std_host::hosted_creche::CrecheLimits;
use serde::Deserialize;
use std::{
    ffi::CString,
    fs::{File, OpenOptions},
    io::{Read, Seek, SeekFrom},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    sync::{atomic::AtomicBool, Arc},
};

#[path = "creche/encounter.rs"]
mod encounter;
#[path = "creche/retained_pico.rs"]
mod retained_pico;
pub(in crate::durable_host) use encounter::{
    CrecheEncounterAdapter, CrecheEncounterController, CrechePackage,
};

// JSON escaping can expand a 256-byte refusal reason sixfold. The
// remaining frame holds the terminal evidence schema and request.
const MINIMUM_TERMINAL_EVIDENCE_BYTES: u64 = 2048;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Parameters {
    slot_identity: String,
    maximum_evidence_bytes: u64,
    maximum_polls: u32,
    minimum_poll_interval_ms: u32,
    image_manifest: PathBuf,
    image_manifest_sha256: String,
    artifact: PathBuf,
    artifact_sha256: String,
    host_configuration: PathBuf,
    host_configuration_sha256: String,
    package_directory: PathBuf,
    maximum_artifact_bytes: u64,
    maximum_manifest_bytes: usize,
}

/// Prior Make inputs and output directory custody. A caller still needs an
/// initialized encounter owner before it can offer the inspected slot.
pub(in crate::durable_host) struct PreparedCreche {
    pub slot_identity: String,
    pub limits: CrecheLimits,
    pub configuration: CheckedHostConfiguration,
    pub image: HostImage,
    pub image_manifest: Vec<u8>,
    pub release: VerifiedHostReleaseBytes,
    /// Exact payload descriptor at byte zero. Packaging must reverify it
    /// while writing since a descriptor does not make the inode immutable.
    pub payload: File,
    pub package_directory: File,
    pub maximum_manifest_bytes: usize,
    pub maximum_artifact_bytes: u64,
    historical_pico: bool,
    encounter_occupied: AtomicBool,
}

impl Parameters {
    fn validate(&self) -> Result<(), String> {
        if self.slot_identity.trim().is_empty()
            || ![
                &self.image_manifest,
                &self.artifact,
                &self.host_configuration,
                &self.package_directory,
            ]
            .iter()
            .all(|path| path.is_absolute())
            || ![
                &self.image_manifest_sha256,
                &self.artifact_sha256,
                &self.host_configuration_sha256,
            ]
            .iter()
            .all(|digest| {
                digest.len() == 64
                    && digest
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            })
            || self.maximum_evidence_bytes < MINIMUM_TERMINAL_EVIDENCE_BYTES
            || !self.limits().valid()
        {
            return Err("Crèche requires an explicit slot, finite limits, absolute paths and pinned SHA-256 identities".into());
        }
        Ok(())
    }

    fn limits(&self) -> CrecheLimits {
        CrecheLimits {
            maximum_evidence_bytes: self.maximum_evidence_bytes,
            maximum_polls: self.maximum_polls,
            minimum_poll_interval_ms: self.minimum_poll_interval_ms,
        }
    }
}

fn open(path: &Path, flags: libc::c_int) -> Result<File, String> {
    OpenOptions::new()
        .read(true)
        .custom_flags(flags | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)
        .map_err(|error| format!("open selected Crèche input: {error}"))
}

fn pinned_read(path: &Path, expected: &str, maximum: u64) -> Result<Vec<u8>, String> {
    let file = open(path, 0)?;
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > maximum {
        return Err("Crèche input violates its finite file bound".into());
    }
    let mut bytes = Vec::new();
    file.take(maximum + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("read selected Crèche input: {error}"))?;
    if bytes.is_empty() || bytes.len() as u64 > maximum {
        return Err("Crèche input changed beyond its finite file bound".into());
    }
    if super::super::digest(&bytes).strip_prefix("sha256:") != Some(expected) {
        return Err("selected Crèche input digest differs from its pin".into());
    }
    Ok(bytes)
}

fn open_payload(directory: &File, name: &str) -> Result<File, String> {
    if name.is_empty() || matches!(name, "." | "..") || name.contains('/') {
        return Err("Crèche release payload must name one local file".into());
    }
    let name = CString::new(name).map_err(|_| "invalid Crèche payload name")?;
    // SAFETY: the directory descriptor and NUL-terminated name stay live for
    // openat. Successful open transfers ownership of a new read descriptor.
    let fd = unsafe {
        libc::openat(
            directory.as_raw_fd(),
            name.as_ptr(),
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        return Err(format!(
            "open selected Crèche payload: {}",
            std::io::Error::last_os_error()
        ));
    }
    let file = unsafe { File::from_raw_fd(fd) };
    if !file
        .metadata()
        .map_err(|error| error.to_string())?
        .is_file()
    {
        return Err("Crèche release payload must be a regular file".into());
    }
    Ok(file)
}

fn parameters(
    initialization: &BaseInitialization,
    catalog: &conduit_host_make::MakeCatalog,
) -> Result<Parameters, String> {
    let contract = catalog
        .initialization_contracts
        .get(CRECHE_IMPLEMENTATION)
        .ok_or("checked Crèche initialization contract is absent")?;
    initialization.checked_values(contract)?;
    let parameters: Parameters =
        serde_json::from_value(serde_json::to_value(initialization).map_err(|e| e.to_string())?)
            .map_err(|e| format!("checked Crèche parameters: {e}"))?;
    parameters.validate()?;
    Ok(parameters)
}

pub(super) fn validate(initialization: &BaseInitialization) -> Result<(), String> {
    parameters(initialization, &conduit_workspace_make::catalog()).map(|_| ())
}

pub(super) fn image_slot(
    initialization: &BaseInitialization,
) -> Result<conduit_std_host::ImageCrecheSlot<'_>, String> {
    let parameters = parameters(initialization, &conduit_workspace_make::catalog())?;
    // Allow for the retained typed Source, IMAGE, release metadata and their
    // backing bytes. Preparation also holds Make catalogues, parser workspace,
    // canonical projections and streaming verification buffers. The UF2 file
    // itself is streamed through one descriptor and never retained in RAM.
    let document_bytes = super::MAXIMUM_SOURCE_BYTES as usize
        + parameters.maximum_manifest_bytes
        + parameters.maximum_manifest_bytes.min(256 * 1024);
    let retained_bytes = 1024 * 1024 + 64 * document_bytes;
    let preparation_bytes = retained_bytes + 16 * 1024 * 1024;
    Ok(conduit_std_host::ImageCrecheSlot {
        pool: parameters.slot_identity.as_str().into(),
        preparation_bytes,
        retained_bytes,
        prepare: Box::new(move || Ok(Box::new(Arc::new(prepare(initialization)?)))),
    })
}

pub(in crate::durable_host) fn prepare(
    initialization: &BaseInitialization,
) -> Result<PreparedCreche, String> {
    let catalog = conduit_workspace_make::catalog();
    let packages = conduit_workspace_make::package_set();
    let parameters = parameters(initialization, &catalog)?;

    let source = pinned_read(
        &parameters.host_configuration,
        &parameters.host_configuration_sha256,
        super::MAXIMUM_SOURCE_BYTES,
    )?;
    let source =
        std::str::from_utf8(&source).map_err(|_| "Crèche destination Source is not UTF-8")?;
    let configuration = conduit_host_make::parse_host_configuration_conduit(source)
        .map_err(|error| format!("Crèche destination Source: {error:?}"))?;
    let image_manifest = pinned_read(
        &parameters.image_manifest,
        &parameters.image_manifest_sha256,
        parameters.maximum_manifest_bytes as u64,
    )?;
    let image: HostImage = serde_json::from_slice(&image_manifest)
        .map_err(|error| format!("Crèche IMAGE: {error}"))?;
    conduit_host_make::verify_image_binding(&image, &image_manifest)
        .map_err(|error| format!("Crèche IMAGE binding: {error:?}"))?;
    let historical_pico = retained_pico::matches(
        &parameters.host_configuration_sha256,
        &parameters.image_manifest_sha256,
        &parameters.artifact_sha256,
        &image,
    );
    let configuration = if historical_pico {
        retained_pico::verify(configuration, &image)?
    } else {
        let checked =
            conduit_host_make::check_host_configuration(configuration, &catalog, &packages)
                .map_err(|error| format!("Crèche destination configuration: {error:?}"))?;
        conduit_host_make::verify_configuration_image(&checked, &image, &catalog)?;
        checked
    };
    let manifest = &image.manifest;
    if manifest.output != SporeOutputKind::Uf2 {
        return Err("selected Crèche preparation currently requires a reviewed UF2 release".into());
    }
    let maximum_manifest_bytes = parameters.maximum_manifest_bytes.min(256 * 1024);
    let bytes = pinned_read(
        &parameters.artifact,
        &parameters.artifact_sha256,
        maximum_manifest_bytes as u64,
    )?;
    let directory = open(
        parameters
            .artifact
            .parent()
            .ok_or("Crèche manifest has no directory")?,
        libc::O_DIRECTORY,
    )?;
    let mut payload = None;
    let release = conduit_host_make::verify_host_release_bytes(
        &bytes,
        &ReleaseTargetProfile {
            target_id: &manifest.target,
            package_id: &manifest.make_package_id,
            output: "uf2",
            builder_adapter: &manifest.builder_adapter,
            deployment_adapter: manifest
                .deployment_adapter
                .as_deref()
                .ok_or("Crèche deployment adapter is absent")?,
        },
        &manifest.source_identity,
        HostReleaseBounds {
            maximum_manifest_bytes,
            maximum_files: 1,
            maximum_file_bytes: parameters.maximum_artifact_bytes,
            maximum_bundle_bytes: parameters.maximum_artifact_bytes,
        },
        |name| {
            let file = open_payload(&directory, name)?;
            payload = Some(file.try_clone().map_err(|error| error.to_string())?);
            Ok(file)
        },
        || false,
    )?;
    if release.manifest().files[0].media_type != "application/x-uf2" {
        return Err("Crèche release must contain one reviewed UF2 payload".into());
    }
    let mut payload = payload.ok_or("Crèche release did not open its UF2 payload")?;
    payload
        .seek(SeekFrom::Start(0))
        .map_err(|error| error.to_string())?;
    let package_directory = open(&parameters.package_directory, libc::O_DIRECTORY)?;
    let metadata = package_directory
        .metadata()
        .map_err(|error| error.to_string())?;
    if metadata.mode() & 0o077 != 0 || metadata.uid() != unsafe { libc::geteuid() } {
        return Err("Crèche package directory must be private to the Host owner".into());
    }

    Ok(PreparedCreche {
        limits: parameters.limits(),
        slot_identity: parameters.slot_identity,
        configuration,
        image,
        image_manifest,
        release,
        payload,
        package_directory,
        maximum_manifest_bytes: parameters.maximum_manifest_bytes,
        maximum_artifact_bytes: parameters.maximum_artifact_bytes,
        historical_pico,
        encounter_occupied: AtomicBool::new(false),
    })
}

#[cfg(test)]
#[path = "creche/tests.rs"]
mod tests;
