//! Stop only the Boot that can attest its own quiescence. A document selects
//! the subject of the local operator's request. It grants no authority.
use super::super::{
    arm_release, bounded_read, digest, installation_read, linux_service_definition, membership,
    owner_lock::OwnershipLock, RuntimeStatus, RUNTIME_SCHEMA,
};
use super::Projection;
use conduit_core::{BootId, HostAdvertisement};
use serde::{Deserialize, Serialize};
use std::{fs, os::unix::fs::MetadataExt, path::Path};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Command {
    review: Projection,
    process_id: u32,
    authorize_stop: bool,
    confirm_restarts_fenced: bool,
}

pub(in crate::durable_host) fn request(
    state: &Path,
    review: &Path,
    process_id: u32,
    confirm_restarts_fenced: bool,
    authorize_stop: bool,
) -> Result<(), String> {
    if !confirm_restarts_fenced || !authorize_stop {
        return Err("member stop requires --authorize-stop and --confirm-restarts-fenced".into());
    }
    let command = Command {
        review: serde_json::from_slice(&bounded_read(review, 16 * 1024)?)
            .map_err(|_| "invalid owner review")?,
        process_id,
        authorize_stop,
        confirm_restarts_fenced,
    };
    crate::durable_host_control::member_stop::request(state, command)?;
    println!("Stop accepted for member process {process_id}. Verify clean exit and marker retirement before handover.");
    Ok(())
}

impl Command {
    pub(crate) fn identity(&self) -> (BootId, u32) {
        (self.review.admitted_boot_id.clone(), self.process_id)
    }

    pub(crate) fn prepare(
        &self,
        state: &Path,
        actual: &HostAdvertisement,
        image: &str,
    ) -> Result<Retirement, &'static str> {
        let r = &self.review;
        if !self.confirm_restarts_fenced
            || !self.authorize_stop
            || self.process_id != std::process::id()
            || r.schema != "conduit.install/current-member-review@1"
            || r.membership_revision == 0
            || r.host_id != actual.host_id
            || r.admitted_boot_id != actual.boot_id
            || r.admitted_offer_generation != actual.offer_generation
            || actual.offer_generation.0 == 0
        {
            return Err("member-stop-scope-mismatch");
        }
        let snapshot = Snapshot::read(state).map_err(|_| "member-stop-state-uncertain")?;
        let marker: RuntimeStatus =
            serde_json::from_slice(&snapshot.marker).map_err(|_| "member-stop-invalid-marker")?;
        let (installed, bytes) = installation_read::read_envelope(&state.join("installation.json"))
            .map_err(|_| "member-stop-invalid-installation")?;
        let binding = installed
            .joined_body_state
            .as_ref()
            .ok_or("member-stop-not-joined")?;
        if bytes != snapshot.selector
            || installed.body_state.is_some()
            || installed.selected_host_configuration.is_some()
            || installed.selected_model.is_some()
            || installed.selected_todo_checkpoint.is_some()
            || installed.selected_speech.is_some()
            || marker.schema != RUNTIME_SCHEMA
            || marker.process_id != self.process_id
            || marker.host_id != actual.host_id.as_str()
            || marker.boot_id != actual.boot_id.as_str()
            || marker.offer_generation != actual.offer_generation.0
            || marker.body_id.as_deref() != Some(r.body_id.as_str())
            || marker.release_bundle_sha256 != installed.release_bundle_sha256
            || binding.credential_sha256 != r.credential_sha256
            || snapshot.marker
                != serde_json::to_vec_pretty(&marker).map_err(|_| "member-stop-invalid-marker")?
            || snapshot.unit
                != linux_service_definition(state, &installed)
                    .map_err(|_| "member-stop-invalid-unit")?
                    .as_bytes()
        {
            return Err("member-stop-state-mismatch");
        }

        let exe = Path::new(&installed.product_executable);
        let running =
            fs::metadata("/proc/self/exe").map_err(|_| "member-stop-unverified-executable")?;
        let selected = regular(exe).map_err(|_| "member-stop-unverified-executable")?;
        let release = state
            .join("releases")
            .join(&installed.release_bundle_sha256[7..]);
        if exe.parent() != Some(release.as_path())
            || exe.canonicalize().ok().as_deref() != Some(exe)
            || running.dev() != selected.dev()
            || running.ino() != selected.ino()
            || digest(
                &bounded_read(exe, super::super::MAXIMUM_RELEASE_FILE_BYTES)
                    .map_err(|_| "member-stop-unverified-executable")?,
            ) != image
        {
            return Err("member-stop-unverified-executable");
        }
        let body = state.join("body");
        let path = Path::new(&binding.credential_path);
        if (path != body.join("membership-credential.json")
            && path
                != body.join(format!(
                    "membership-credential-{}.json",
                    r.credential_sha256
                )))
            || regular(path).is_err()
            || regular(&body.join("member-continuity-key.json")).is_err()
        {
            return Err("member-stop-invalid-membership");
        }
        let credential = membership::load_joined_credential(state, &installed)
            .map_err(|_| "member-stop-invalid-membership")?;
        if credential.host_id != actual.host_id
            || credential.boot_id != actual.boot_id
            || credential.body_id != r.body_id
            || credential.part_id != r.part_id
            || membership::check_member_key(state, &credential, &r.member_key_sha256).is_err()
        {
            return Err("member-stop-membership-mismatch");
        }
        Retirement::pin(state, snapshot, r.clone()).map_err(|_| "member-stop-lost-marker")
    }
}

pub(super) fn regular(path: &Path) -> Result<fs::Metadata, String> {
    let m = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !m.is_file() || m.nlink() != 1 || m.mode() & 0o022 != 0 {
        return Err("unexpected installed file custody".into());
    }
    Ok(m)
}

// The service holds the two cooperative installation locks. Pin the directory
// entry as well as its bytes until after listener and runtime destruction.
#[derive(PartialEq, Eq)]
struct Snapshot {
    marker: Vec<u8>,
    marker_dev: u64,
    marker_ino: u64,
    selector: Vec<u8>,
    unit: Vec<u8>,
}
impl Snapshot {
    fn read(state: &Path) -> Result<Self, String> {
        if !state.is_absolute() || state.canonicalize().map_err(|e| e.to_string())? != state {
            return Err("physical installed state path required".into());
        }
        for dir in [state.to_path_buf(), state.join("body")] {
            let m = fs::symlink_metadata(dir).map_err(|e| e.to_string())?;
            if !m.is_dir() || m.mode() & 0o077 != 0 || m.uid() != unsafe { libc::geteuid() } {
                return Err("member state must remain private".into());
            }
        }
        arm_release::require_no_pending(state)?;
        for name in [
            "body/pending-join.json",
            "body/owner-transaction.json",
            "body/admission-transaction.json",
            "body/recording-generation.json",
            "remote-cancellation.signal",
            "remote-cancellation.signal.pending",
            "runtime.tmp",
            "installation.tmp",
        ] {
            match fs::symlink_metadata(state.join(name)) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                _ => return Err("member transition pending or unknown".into()),
            }
        }
        let path = state.join("runtime.json");
        let marker = regular(&path)?;
        let read = |file: &str| {
            let path = state.join(file);
            regular(&path)?;
            bounded_read(&path, 64 * 1024)
        };
        Ok(Self {
            marker_dev: marker.dev(),
            marker_ino: marker.ino(),
            marker: bounded_read(&path, 64 * 1024)?,
            selector: read("installation.json")?,
            unit: read("conduit-host.service")?,
        })
    }
}

pub(crate) struct Retirement {
    snapshot: Snapshot,
    review: Projection,
    // Prevent inode reuse between acceptance and the final comparison.
    _marker: fs::File,
}
impl Retirement {
    fn pin(state: &Path, snapshot: Snapshot, review: Projection) -> Result<Self, String> {
        let marker = fs::File::open(state.join("runtime.json")).map_err(|e| e.to_string())?;
        let entry = marker.metadata().map_err(|e| e.to_string())?;
        if entry.dev() != snapshot.marker_dev || entry.ino() != snapshot.marker_ino {
            return Err("member marker changed before acceptance".into());
        }
        Ok(Self {
            snapshot,
            _marker: marker,
            review,
        })
    }
    pub(in crate::durable_host) fn retire(
        self,
        state: &Path,
        host: &OwnershipLock,
        body: &OwnershipLock,
    ) -> Result<(), String> {
        if !host.still_names(&state.join("host-owner.lock"))
            || !body.still_names(&state.join("body-owner.lock"))
            || self.snapshot != Snapshot::read(state)?
        {
            return Err("member stop lost exact state custody; keep restart fenced".into());
        }
        super::release::record_stop(
            state,
            &self.snapshot.selector,
            &self.snapshot.unit,
            self.review,
        )?;
        fs::remove_file(state.join("runtime.json"))
            .map_err(|e| format!("member marker retirement failed: {e}"))?;
        fs::File::open(state)
            .and_then(|f| f.sync_all())
            .map_err(|_| "member marker durability unknown; keep restart fenced".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::durable_host::owner_lock;

    #[test]
    fn change_after_acceptance_preserves_the_marker_even_for_identical_replacement_bytes() {
        for changed in [
            "runtime.json",
            "installation.json",
            "host-owner.lock",
            "body-owner.lock",
            "body/admission-transaction.json",
            "remote-cancellation.signal.pending",
        ] {
            let fixture = membership::producer_fixture();
            membership::complete_fixture_join(&fixture).unwrap();
            let state = &fixture.root;
            let host = owner_lock::acquire(state).unwrap();
            let body = owner_lock::body(state).unwrap();
            let marker = state.join("runtime.json");
            // Fault injection only at the filesystem commit boundary.
            fs::write(&marker, b"original").unwrap();
            let installation =
                super::super::super::read_installation(&state.join("installation.json")).unwrap();
            let credential = membership::load_joined_credential(state, &installation).unwrap();
            let review = Projection::from_admission(
                &credential,
                conduit_core::OfferGeneration(1),
                1,
                [1; 32],
            )
            .unwrap();
            let stop = Retirement::pin(state, Snapshot::read(state).unwrap(), review).unwrap();
            let replacement = state.join("replacement");
            fs::write(
                &replacement,
                if changed == "runtime.json" {
                    b"original"
                } else {
                    b"replaced"
                },
            )
            .unwrap();
            fs::rename(replacement, state.join(changed)).unwrap();
            assert!(stop.retire(state, &host, &body).is_err(), "{changed}");
            assert_eq!(fs::read(&marker).unwrap(), b"original");
        }
    }
}
