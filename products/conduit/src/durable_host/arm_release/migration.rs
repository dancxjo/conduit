//! Stopped local selection only. Trusted inputs are independent operator review
//! and the original member's private state. Neither grants a new membership.
use super::*;
use crate::cli::MemberMigration;
use std::os::unix::fs::MetadataExt;

#[path = "migration/transaction.rs"]
mod transaction;
use transaction::Pair;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    schema: String,
    target_id: String,
    legacy_manifest_sha256: String,
    manifest_sha256: String,
    selector_sha256: String,
    unit_sha256: String,
    host_id: String,
    body_id: String,
    part_id: String,
    credential_sha256: String,
    member_key_sha256: String,
}

fn regular(path: &Path) -> Result<fs::Metadata, String> {
    let m = fs::symlink_metadata(path).map_err(|e| format!("inspect migration input: {e}"))?;
    if !m.is_file() || m.nlink() != 1 || m.mode() & 0o022 != 0 {
        return Err("migration requires a regular single-link file without shared writes".into());
    }
    Ok(m)
}

fn private(path: &Path, dir: bool) -> Result<(), String> {
    let m = if dir {
        fs::symlink_metadata(path).map_err(|e| format!("inspect private member directory: {e}"))?
    } else {
        regular(path)?
    };
    if m.is_dir() != dir || m.uid() != unsafe { libc::geteuid() } || m.mode() & 0o077 != 0 {
        return Err("migration requires private state owned by the current account".into());
    }
    Ok(())
}

fn absent(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(format!(
            "migration requires absent {}",
            path.file_name().unwrap_or_default().to_string_lossy()
        )),
    }
}

fn pinned(path: &Path, cap: u64, expected: &str) -> Result<Vec<u8>, String> {
    regular(path)?;
    let bytes = bounded_read(path, cap)?;
    if digest(&bytes) != expected {
        return Err("migration input differs from independent review".into());
    }
    Ok(bytes)
}

impl Review {
    fn open(options: &MemberMigration) -> Result<Self, String> {
        if !options.authorize_stopped_migration {
            return Err(
                "migration requires --authorize-stopped-migration and independent review".into(),
            );
        }
        let review: Self =
            serde_json::from_slice(&pinned(&options.review, 16 * 1024, &options.review_sha256)?)
                .map_err(|_| "invalid ARM64 member review")?;
        if review.schema != "conduit.install/arm64-member-migration@1"
            || [&review.host_id, &review.body_id, &review.part_id]
                .iter()
                .any(|v| v.trim().is_empty() || v.len() > 256)
            || [
                &review.manifest_sha256,
                &review.legacy_manifest_sha256,
                &review.selector_sha256,
                &review.unit_sha256,
                &review.credential_sha256,
                &review.member_key_sha256,
            ]
            .iter()
            .any(|d| !valid_digest(d))
        {
            return Err("incomplete ARM64 member review".into());
        }
        Ok(review)
    }

    fn member(&self, state: &Path, prior: &Installation) -> Result<(), String> {
        let binding = prior
            .joined_body_state
            .as_ref()
            .ok_or("legacy migration requires an existing joined member")?;
        if prior.schema != INSTALL_SCHEMA
            || prior.body_state.is_some()
            || prior.host_id != self.host_id
            || binding.body_id != self.body_id
            || binding.part_id != self.part_id
            || binding.credential_sha256 != self.credential_sha256
        {
            return Err("legacy member scope differs from independent review".into());
        }
        let body = state.join("body");
        private(&body, true)?;
        absent(&body.join("pending-join.json"))?;
        let cred = Path::new(&binding.credential_path);
        if cred != body.join("membership-credential.json")
            && cred
                != body.join(format!(
                    "membership-credential-{}.json",
                    self.credential_sha256
                ))
        {
            return Err("foreign membership credential path".into());
        }
        regular(cred)?;
        private(&body.join("member-continuity-key.json"), false)?;
        let credential = membership::load_joined_credential(state, prior)?;
        membership::check_member_key(state, &credential, &self.member_key_sha256)?;
        if let Some(selection) = &prior.selected_host_configuration {
            if selection.checked()?.profile().target.key() != self.target_id {
                return Err("retained Host configuration targets another board".into());
            }
        }
        Ok(())
    }

    // The original off-device builder sealed exactly one product. Check its
    // original manifest and stored bytes, never manufacture an ABI receipt.
    fn legacy(
        &self,
        state: &Path,
        manifest: &ReleaseManifest,
        prior: &Installation,
    ) -> Result<(), String> {
        validate_manifest(manifest)?;
        if manifest.target_id.as_ref() != Some(&self.target_id)
            || manifest.make_package_id.as_deref() != Some("conduit-host-raspberry-pi@1")
            || manifest.output.as_deref() != Some("native-bundle")
            || manifest.builder_adapter.as_deref()
                != Some("conduit-host-raspberry-pi/build-raspios-native@1")
            || manifest.deployment_adapter.as_deref()
                != Some("conduit-host-raspberry-pi/install-raspios-package@1")
            || !basis::git_sha(&manifest.source_identity)
            || manifest.source_identity != prior.release_source_identity
            || manifest.bundle_sha256 != prior.release_bundle_sha256
            || manifest.files.len() != 1
            || manifest.files[0].path != PRODUCT
        {
            return Err("not the exact legacy single-product ARM64 predecessor".into());
        }
        let root = state.join("releases").join(&manifest.bundle_sha256[7..]);
        let product = root.join(PRODUCT);
        if product != Path::new(&prior.product_executable)
            || product.canonicalize().map_err(|e| e.to_string())? != product
            || regular(&product)?.mode() & 0o100 == 0
            || fs::read_dir(&root)
                .map_err(|e| e.to_string())?
                .take(2)
                .count()
                != 1
        {
            return Err("legacy executable is outside its unique immutable release".into());
        }
        verify_release_file(&root, &manifest.files[0])?;
        basis::check_elf(&root)
    }
}

fn locked(state: &Path) -> Result<(owner_lock::OwnershipLock, owner_lock::OwnershipLock), String> {
    if !state.is_absolute() || state.canonicalize().map_err(|e| e.to_string())? != state {
        return Err("use the exact original absolute state directory".into());
    }
    private(state, true)?;
    for name in ["host-owner.lock", "body-owner.lock"] {
        let path = state.join(name);
        if absent(&path).is_err() {
            regular(&path)?;
        }
    }
    let locks = (owner_lock::acquire(state)?, owner_lock::body(state)?);
    crate::durable_host::member_review::release::no_pending(state)?;
    absent(&state.join("runtime.json"))?;
    let token = state.join("control.token");
    private(&token, false)?;
    if regular(&token)?.len() != 32 {
        return Err("missing original local control custody".into());
    }
    Ok(locks)
}

pub(in crate::durable_host) fn migrate(options: MemberMigration) -> Result<(), String> {
    let review = Review::open(&options)?;
    if !cfg!(target_arch = "aarch64") || review.target_id != running_target_id()? {
        return Err("requires independently reviewed actual ARM64 board".into());
    }
    let bytes = pinned(&options.manifest, 256 * 1024, &review.manifest_sha256)?;
    let manifest: ReleaseManifest =
        serde_json::from_slice(&bytes).map_err(|_| "invalid new release manifest")?;
    validate_manifest(&manifest)?;
    let bundle = options
        .manifest
        .parent()
        .ok_or("missing release directory")?;
    for file in &manifest.files {
        verify_release_file(bundle, file)?;
    }
    verify_running_image(&manifest, Path::new("/proc/self/exe"))?;
    let reviewed =
        Reviewed::validate(bundle, &manifest)?.ok_or("reviewed ARM64 release required")?;
    transition(&options, &review, &reviewed, &manifest, &bytes)
}

// Only the outer native entry can supply the checked destination. Both the
// initial transition and explicit interrupted recovery take the same locks.
fn transition(
    options: &MemberMigration,
    review: &Review,
    reviewed: &Reviewed,
    manifest: &ReleaseManifest,
    bytes: &[u8],
) -> Result<(), String> {
    let state = &options.state_dir;
    let _locks = locked(state)?;
    let (before, prior) = checked_predecessor(options, review)?;
    stage(options, reviewed, manifest, bytes)?;
    let candidate = replacement(state, prior, manifest)?;
    // Reopen the installed candidate and reverify even during recovery.
    reviewed.predecessor(state, &candidate)?;
    let after = Pair::destination(state, &candidate)?;
    transaction::select(options, before, after)
}

// Bind recovery to byte-identical retained files, too. In particular the
// bundle ID alone does not cover the manifest's other fields or its encoding.
fn stage(
    options: &MemberMigration,
    reviewed: &Reviewed,
    manifest: &ReleaseManifest,
    bytes: &[u8],
) -> Result<(), String> {
    let state = &options.state_dir;
    let dir = state.join("releases").join(
        manifest
            .bundle_sha256
            .strip_prefix("sha256:")
            .ok_or("missing destination release identity")?,
    );
    let retained = Some((reviewed.manifest_name(), bytes));
    let check_layout = || -> Result<(), String> {
        if dir.canonicalize().map_err(|e| e.to_string())? != dir {
            return Err("migration destination must be a real release directory".into());
        }
        for file in &manifest.files {
            regular(&dir.join(&file.path))?;
        }
        regular(&dir.join(reviewed.manifest_name()))?;
        verify_retained_manifest(&dir, retained)
    };
    if !options.recover_interrupted {
        if absent(&dir).is_err() {
            check_layout()?;
        }
        install_immutable_release(
            options.manifest.parent().ok_or("missing bundle")?,
            state,
            manifest,
            retained,
        )?;
    }
    check_layout()?;
    if regular(&dir.join(PRODUCT))?.mode() & 0o100 == 0 {
        return Err("reviewed ARM64 product is not executable".into());
    }
    Ok(())
}

fn replacement(
    state: &Path,
    mut prior: Installation,
    manifest: &ReleaseManifest,
) -> Result<Installation, String> {
    validate_manifest(manifest)?;
    if manifest.bundle_sha256 == prior.release_bundle_sha256 {
        return Err("legacy release is not a replacement".into());
    }
    let dir = state.join("releases").join(&manifest.bundle_sha256[7..]);
    prior
        .release_bundle_sha256
        .clone_from(&manifest.bundle_sha256);
    prior
        .release_source_identity
        .clone_from(&manifest.source_identity);
    prior.product_executable = dir
        .join(PRODUCT)
        .to_str()
        .ok_or("invalid release path")?
        .to_owned();
    Ok(prior)
}

fn checked_predecessor(
    options: &MemberMigration,
    review: &Review,
) -> Result<(Pair, Installation), String> {
    let state = &options.state_dir;
    let old: ReleaseManifest = serde_json::from_slice(&pinned(
        &options.legacy_manifest,
        256 * 1024,
        &review.legacy_manifest_sha256,
    )?)
    .map_err(|_| "invalid original release manifest")?;
    let before = Pair::predecessor(options)?;
    if digest(&before.selector) != review.selector_sha256
        || digest(&before.unit) != review.unit_sha256
    {
        return Err("legacy selector or unit changed since review".into());
    }
    let prior: Installation =
        serde_json::from_slice(&before.selector).map_err(|_| "invalid legacy selection")?;
    if serde_json::to_vec_pretty(&prior).map_err(|e| e.to_string())? != before.selector {
        return Err("legacy selector cannot be preserved exactly".into());
    }
    review.legacy(state, &old, &prior)?;
    review.member(state, &prior)?;
    if linux_service_definition(state, &prior)?.as_bytes() != before.unit {
        return Err("legacy service is not bound to this installation".into());
    }
    if !options.recover_interrupted {
        // Validate all retained equipment under its normal current contracts.
        read_installation(&state.join(SELECTOR))?;
    }
    Ok((before, prior))
}

#[cfg(test)]
#[path = "migration/tests.rs"]
mod tests;
