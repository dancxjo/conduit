//! Reviewed ARM64 stopped installation custody. This is not Body admission.
use super::*;

const RECEIPT: &str = "linux-aarch64-build.json";
const PRODUCT: &str = "conduit-linux-aarch64";
const MARKER: &str = "arm64-install-pending.json";
const UNIT: &str = "conduit-host.service";
const SELECTOR: &str = "installation.json";

pub(super) struct Reviewed {
    manifest_name: String,
}

impl Reviewed {
    pub(super) fn validate(
        root: &Path,
        manifest: &ReleaseManifest,
    ) -> Result<Option<Self>, String> {
        if !requires_reviewed_receipt(
            cfg!(all(target_os = "linux", target_arch = "aarch64")),
            manifest,
        )? {
            return Ok(None);
        }
        let target = running_target_id()?;
        let machine = target
            .strip_prefix("std/aarch64/")
            .filter(|machine| {
                matches!(
                    *machine,
                    "raspberry-pi-3-model-b-plus-rev-1.3" | "raspberry-pi-5-model-b-rev-1.1-8gb"
                )
            })
            .ok_or("reviewed ARM64 installer requires its actual exact Linux board")?;
        validate_basis(root, manifest, target, machine)?;
        verify_loader(&root.join(PRODUCT))?;
        Ok(Some(Self {
            manifest_name: format!("linux-aarch64-{machine}.json"),
        }))
    }

    pub(super) fn manifest_name(&self) -> &str {
        &self.manifest_name
    }

    /// A verified predecessor is required before replacing an installed selector.
    /// Legacy installations need an explicit reviewed migration, not a pretend rollback.
    pub(super) fn predecessor(&self, state: &Path, prior: &Installation) -> Result<(), String> {
        let identity = prior
            .release_bundle_sha256
            .strip_prefix("sha256:")
            .ok_or("invalid predecessor release identity")?;
        let root = state.join("releases").join(identity);
        let bytes = bounded_read(&root.join(&self.manifest_name), 256 * 1024)
            .map_err(|_| "ARM64 upgrade requires the prior exact retained verified board manifest; preserve current state and recover the reviewed predecessor bundle before migration".to_owned())?;
        let manifest: ReleaseManifest =
            serde_json::from_slice(&bytes).map_err(|e| format!("predecessor manifest: {e}"))?;
        validate_manifest(&manifest)?;
        if manifest.bundle_sha256 != prior.release_bundle_sha256
            || manifest.source_identity != prior.release_source_identity
            || root
                .join(PRODUCT)
                .canonicalize()
                .map_err(|e| e.to_string())?
                != Path::new(&prior.product_executable)
                    .canonicalize()
                    .map_err(|e| e.to_string())?
        {
            return Err("retained ARM64 predecessor conflicts with installed selector".into());
        }
        for file in &manifest.files {
            verify_release_file(&root, file)?;
        }
        Self::validate(&root, &manifest)?
            .ok_or("retained predecessor is not a reviewed ARM64 bundle")?;
        Ok(())
    }
}

// An actual native ARM64 Host never falls back to the legacy install path,
// even if an executable is renamed or a purported manifest omits its receipt.
fn requires_reviewed_receipt(
    native_arm64: bool,
    manifest: &ReleaseManifest,
) -> Result<bool, String> {
    let has_receipt = manifest.files.iter().any(|file| file.path == RECEIPT);
    if !has_receipt && (native_arm64 || manifest.files.iter().any(|file| file.path == PRODUCT)) {
        return Err("ARM64 installation requires its reviewed ABI receipt; legacy release remains unchanged".into());
    }
    Ok(has_receipt)
}

pub(super) fn sync_directory(path: &Path) -> Result<(), String> {
    let directory = fs::File::open(path)
        .map_err(|e| format!("open ARM64 durable directory {}: {e}", path.display()))?;
    if !directory.metadata().map_err(|e| e.to_string())?.is_dir() {
        return Err("ARM64 durable directory is not a directory".into());
    }
    directory
        .sync_all()
        .map_err(|e| format!("sync ARM64 durable directory {}: {e}", path.display()))
}

/// Create each missing state ancestor with its parent durable before proceeding.
/// Do not select a release under an uncommitted state-directory name.
pub(super) fn prepare_state_directory(path: &Path) -> Result<std::path::PathBuf, String> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|e| e.to_string())?
            .join(path)
    };
    let mut missing = Vec::new();
    let mut cursor = absolute.as_path();
    loop {
        match fs::metadata(cursor) {
            Ok(metadata) if metadata.is_dir() => break,
            Ok(_) => return Err("ARM64 state ancestor is not a directory".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                missing.push(cursor);
                cursor = cursor
                    .parent()
                    .ok_or("ARM64 state directory has no existing ancestor")?;
            }
            Err(e) => return Err(format!("inspect ARM64 state directory: {e}")),
        }
    }
    for directory in missing.iter().rev() {
        fs::create_dir(directory).map_err(|e| format!("create ARM64 state directory: {e}"))?;
        sync_directory(directory.parent().ok_or("ARM64 directory has no parent")?)?;
    }
    let state = absolute
        .canonicalize()
        .map_err(|e| format!("resolve ARM64 state directory: {e}"))?;
    let parent = state
        .parent()
        .ok_or("ARM64 state directory cannot be the filesystem root")?;
    restrict_directory(&state)?;
    sync_directory(&state)?;
    sync_directory(parent)?;
    Ok(state)
}

/// The package is checked before this operation; additionally require regular
/// retained files, apply executable mode before fsync, and persist the full
/// directory's names before its parent is atomically promoted.
pub(super) fn sync_release(
    root: &Path,
    manifest: &ReleaseManifest,
    retained_name: &str,
) -> Result<(), String> {
    if !fs::symlink_metadata(root)
        .map_err(|e| e.to_string())?
        .is_dir()
    {
        return Err("ARM64 immutable release is not a real directory".into());
    }
    for file in manifest
        .files
        .iter()
        .map(|file| file.path.as_str())
        .chain(std::iter::once(retained_name))
    {
        let path = root.join(file);
        if !fs::symlink_metadata(&path)
            .map_err(|e| e.to_string())?
            .is_file()
        {
            return Err(format!(
                "ARM64 immutable release file is not regular: {file}"
            ));
        }
        if file == PRODUCT {
            make_executable(&path)?;
        }
        fs::File::open(&path)
            .and_then(|file| file.sync_all())
            .map_err(|e| format!("sync ARM64 immutable release file {}: {e}", path.display()))?;
    }
    sync_directory(root)
}

/// Stale service-manager ExecStart must not advertise or recover a newly
/// selected release while an older executable is actually running.
pub(super) fn require_running_executable(state: &Path) -> Result<(), String> {
    if !cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        return Ok(());
    }
    let (installation, _) = super::installation_read::read_envelope(&state.join(SELECTOR))?;
    let current =
        std::env::current_exe().map_err(|e| format!("observe ARM64 executing product: {e}"))?;
    compare_executable(&installation, &current)?;
    let target = running_target_id()?;
    let machine = target
        .strip_prefix("std/aarch64/")
        .ok_or("actual ARM64 board required")?;
    let identity = installation
        .release_bundle_sha256
        .strip_prefix("sha256:")
        .ok_or("invalid selected ARM64 release digest")?;
    let root = state.join("releases").join(identity);
    let expected_path = root
        .join(PRODUCT)
        .canonicalize()
        .map_err(|e| format!("resolve retained ARM64 product: {e}"))?;
    if current.canonicalize().map_err(|e| e.to_string())? != expected_path {
        return Err("executing product is outside the selected immutable ARM64 release".into());
    }
    let manifest: ReleaseManifest = serde_json::from_slice(&bounded_read(
        &root.join(format!("linux-aarch64-{machine}.json")),
        256 * 1024,
    )?)
    .map_err(|e| format!("selected ARM64 release manifest: {e}"))?;
    validate_manifest(&manifest)?;
    if manifest.bundle_sha256 != installation.release_bundle_sha256
        || manifest.source_identity != installation.release_source_identity
        || manifest.target_id.as_deref() != Some(target)
        || !requires_reviewed_receipt(true, &manifest)?
    {
        return Err(
            "executing product release basis conflicts with the selected ARM64 manifest".into(),
        );
    }
    verify_running_image(&manifest, Path::new("/proc/self/exe"))
}
fn compare_executable(installation: &Installation, current: &Path) -> Result<(), String> {
    let current = current
        .canonicalize()
        .map_err(|e| format!("resolve ARM64 executing product: {e}"))?;
    let selected = Path::new(&installation.product_executable)
        .canonicalize()
        .map_err(|e| format!("resolve ARM64 selected product: {e}"))?;
    if current != selected {
        return Err("executing ARM64 product differs from exact selected immutable release; keep service stopped and reload its reviewed unit before explicit activation".into());
    }
    Ok(())
}

// /proc/self/exe refers to the executing inode, not a replacement at its name.
fn verify_running_image(manifest: &ReleaseManifest, running: &Path) -> Result<(), String> {
    let expected = manifest
        .files
        .iter()
        .find(|file| file.path == PRODUCT)
        .ok_or("selected ARM64 manifest lacks executable")?;
    let bytes = bounded_read(running, MAXIMUM_RELEASE_FILE_BYTES)?;
    if bytes.len() as u64 != expected.bytes || digest(&bytes) != expected.sha256 {
        return Err("running executable bytes differ from selected immutable ARM64 release".into());
    }
    Ok(())
}

#[derive(Deserialize)]
struct Receipt {
    schema: String,
    source_identity: String,
    source_tree: String,
    target: String,
    native_display: bool,
    artifact: ReceiptArtifact,
    abi: Abi,
    profiles: Vec<Profile>,
}
#[derive(Deserialize)]
struct ReceiptArtifact {
    path: String,
    bytes: u64,
    sha256: String,
}
#[derive(Deserialize)]
struct Abi {
    elf_class: u32,
    elf_machine: u32,
    interpreter: String,
    declared_maximum_imported_glibc: String,
    highest_imported_glibc: String,
    direct_dependencies: Vec<Dependency>,
}
#[derive(Deserialize)]
struct Dependency {
    soname: String,
}
#[derive(Deserialize)]
struct Profile {
    target_id: String,
    profile_artifact: String,
    profile_sha256: String,
    image_artifact: String,
    image_sha256: String,
}
fn git_sha(value: &str) -> bool {
    value.len() == 40
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn validate_basis(
    root: &Path,
    manifest: &ReleaseManifest,
    target: &str,
    machine: &str,
) -> Result<(), String> {
    if manifest.target_id.as_deref() != Some(target)
        || manifest.make_package_id.as_deref() != Some("conduit-host-raspberry-pi@1")
        || manifest.output.as_deref() != Some("native-bundle")
        || manifest.builder_adapter.as_deref()
            != Some("conduit-host-raspberry-pi/build-raspios-native@1")
        || manifest.deployment_adapter.as_deref()
            != Some("conduit-host-raspberry-pi/install-raspios-package@1")
        || !git_sha(&manifest.source_identity)
        || manifest
            .files
            .iter()
            .any(|file| Path::new(&file.path).components().count() != 1)
    {
        return Err("reviewed ARM64 manifest target/source/layout mismatch".into());
    }
    let file = |name: &str| {
        manifest
            .files
            .iter()
            .find(|file| file.path == name)
            .ok_or_else(|| format!("reviewed ARM64 bundle missing {name}"))
    };
    for name in [
        RECEIPT,
        "install-linux-aarch64.sh",
        "install-linux-aarch64.py",
    ] {
        file(name)?;
    }
    if manifest
        .files
        .iter()
        .any(|file| file.path == format!("linux-aarch64-{machine}.json"))
    {
        return Err("ARM64 retained manifest collides with declared bundle file".into());
    }
    let product = file(PRODUCT)?;
    let receipt: Receipt = serde_json::from_slice(&bounded_read(&root.join(RECEIPT), 256 * 1024)?)
        .map_err(|e| format!("ARM64 ABI receipt: {e}"))?;
    let abi = receipt.abi;
    if receipt.schema != "conduit.release/hosted-linux-aarch64-abi@1"
        || receipt.source_identity != manifest.source_identity
        || !git_sha(&receipt.source_tree)
        || receipt.target != "aarch64-unknown-linux-gnu"
        || receipt.artifact.path != PRODUCT
        || receipt.artifact.bytes != product.bytes
        || receipt.artifact.sha256 != product.sha256
        || abi.elf_class != 64
        || abi.elf_machine != 183
        || abi.interpreter != "/lib/ld-linux-aarch64.so.1"
        || abi.declared_maximum_imported_glibc != "2.39"
    {
        return Err("reviewed ARM64 ABI/source/executable identity mismatch".into());
    }
    let version = abi
        .highest_imported_glibc
        .split('.')
        .map(str::parse::<u32>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| "invalid ABI version")?;
    if !matches!(version.as_slice(), [2, minor, patch] if (17..39).contains(minor) || (*minor == 39 && *patch == 0))
    {
        return Err("ARM64 imported GLIBC exceeds reviewed compatibility".into());
    }
    let needed = abi
        .direct_dependencies
        .iter()
        .map(|dependency| dependency.soname.as_str())
        .collect::<BTreeSet<_>>();
    if needed.len() != abi.direct_dependencies.len()
        || !needed.contains("libc.so.6")
        || (receipt.native_display && !needed.contains("libSDL2-2.0.so.0"))
    {
        return Err("reviewed ARM64 direct dependency receipt mismatch".into());
    }
    let mut profiles = receipt.profiles.iter().filter(|p| p.target_id == target);
    let profile = profiles
        .next()
        .ok_or("missing reviewed ARM64 board profile")?;
    if profiles.next().is_some()
        || profile.profile_artifact != format!("{machine}-aarch64-linux.host.conduit")
        || profile.image_artifact != format!("{machine}-aarch64-linux.image.json")
        || file(&profile.profile_artifact)?.sha256 != profile.profile_sha256
        || file(&profile.image_artifact)?.sha256 != profile.image_sha256
    {
        return Err("reviewed ARM64 board profile/image identity mismatch".into());
    }
    use std::io::Read;
    let mut header = [0u8; 64];
    fs::File::open(root.join(PRODUCT))
        .and_then(|mut f| f.read_exact(&mut header))
        .map_err(|e| format!("ARM64 ELF header: {e}"))?;
    if header[..7] != *b"\x7fELF\x02\x01\x01"
        || !matches!(u16::from_le_bytes([header[16], header[17]]), 2 | 3)
        || u16::from_le_bytes([header[18], header[19]]) != 183
    {
        return Err("wrong actual ARM64 ELF machine".into());
    }
    Ok(())
}

fn verify_loader(product: &Path) -> Result<(), String> {
    // The actual installed loader resolves library and imported symbol versions;
    // --verify/--list never invoke the product main or its durable service.
    let product = product.canonicalize().map_err(|e| e.to_string())?;
    for option in ["--verify", "--list"] {
        let mut child = std::process::Command::new("/lib/ld-linux-aarch64.so.1")
            .arg(option)
            .arg(&product)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("LC_ALL", "C")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("ARM64 loader preflight: {e}"))?;
        let stdout = child.stdout.take().ok_or("missing ARM64 loader stdout")?;
        let stderr = child.stderr.take().ok_or("missing ARM64 loader stderr")?;
        std::thread::scope(|scope| -> Result<(), String> {
            // Drain both pipes concurrently to avoid a blocked child. Stop at
            // a bounded size, closing the pipe if the loader exceeds it.
            let stdout = scope.spawn(move || read_loader_diagnostic(stdout));
            let stderr = scope.spawn(move || read_loader_diagnostic(stderr));
            let status = wait_for_loader(&mut child);
            let stdout = stdout
                .join()
                .map_err(|_| "ARM64 loader stdout reader failed")??;
            let stderr = stderr
                .join()
                .map_err(|_| "ARM64 loader stderr reader failed")??;
            if !status? || !loader_diagnostics_clean(&stdout, &stderr) {
                return Err("installed ARM64 loader/dependency/version preflight refused; review system runtime packages".into());
            }
            Ok(())
        })?;
    }
    Ok(())
}
fn wait_for_loader(child: &mut std::process::Child) -> Result<bool, String> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status.success()),
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(25))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(
                    "installed ARM64 loader preflight could not complete within its bound".into(),
                );
            }
        }
    }
}
const MAX_LOADER_DIAGNOSTIC: u64 = 256 * 1024;
fn read_loader_diagnostic(reader: impl std::io::Read) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    reader
        .take(MAX_LOADER_DIAGNOSTIC + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("read ARM64 loader diagnostic: {e}"))?;
    if bytes.len() as u64 > MAX_LOADER_DIAGNOSTIC {
        return Err("ARM64 loader output exceeded its finite bound".into());
    }
    Ok(bytes)
}
fn loader_diagnostics_clean(stdout: &[u8], stderr: &[u8]) -> bool {
    stderr.is_empty() && !String::from_utf8_lossy(stdout).contains("not found")
}

/// Every ordinary installation reader refuses an interrupted selector/unit pair.
/// The exact private predecessor bytes are retained only under the state lock.
pub(super) fn require_no_pending(state: &Path) -> Result<(), String> {
    match fs::symlink_metadata(state.join(MARKER)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Ok(_) => Err("interrupted ARM64 installation; explicitly reinstall the retained predecessor bundle to recover before starting".into()),
        Err(e) => Err(format!("inspect ARM64 installation fence: {e}")),
    }
}

#[derive(Serialize, Deserialize)]
struct Pending {
    predecessor: Option<String>,
    requested: String,
    selector: Option<Vec<u8>>,
    unit: Option<Vec<u8>>,
}
#[cfg(target_os = "linux")]
fn prior_file(path: &Path, cap: u64) -> Result<Option<Vec<u8>>, String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Ok(metadata) if metadata.is_file() => bounded_read(path, cap).map(Some),
        Ok(_) => Err("nonregular previous ARM64 installation state".into()),
        Err(e) => Err(e.to_string()),
    }
}
fn restore_file(path: &Path, value: Option<&[u8]>) -> Result<(), String> {
    match value {
        Some(bytes) => write_bytes_atomic(path, bytes),
        None => match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        },
    }
}
fn clear(state: &Path) -> Result<(), String> {
    fs::remove_file(state.join(MARKER)).map_err(|e| e.to_string())?;
    fs::File::open(state)
        .and_then(|directory| directory.sync_all())
        .map_err(|e| e.to_string())
}
fn restore(state: &Path, pending: &Pending) -> Result<(), String> {
    restore_file(&state.join(UNIT), pending.unit.as_deref())?;
    restore_file(&state.join(SELECTOR), pending.selector.as_deref())?;
    clear(state)
}

/// Recovery is explicit: the selected, independently verified old release must
/// match the fenced predecessor. First-install interruption may only retry its
/// exact original reviewed bundle. No service or Body is activated.
pub(super) fn recover(
    reviewed: &Reviewed,
    state: &Path,
    requested: &ReleaseManifest,
) -> Result<(), String> {
    if require_no_pending(state).is_ok() {
        return Ok(());
    }
    let pending: Pending = serde_json::from_slice(&bounded_read(&state.join(MARKER), 1024 * 1024)?)
        .map_err(|e| format!("ARM64 installation recovery marker: {e}"))?;
    let expected = pending.predecessor.as_ref().unwrap_or(&pending.requested);
    if &requested.bundle_sha256 != expected {
        return Err("interrupted ARM64 installation requires the exact retained predecessor (or original first-install) bundle".into());
    }
    if let Some(bytes) = &pending.selector {
        let prior: Installation = serde_json::from_slice(bytes)
            .map_err(|e| format!("retained ARM64 predecessor: {e}"))?;
        if Some(&prior.release_bundle_sha256) != pending.predecessor.as_ref()
            || prior.release_source_identity != requested.source_identity
            || pending.unit.is_none()
        {
            return Err("ARM64 recovery marker does not bind the verified predecessor".into());
        }
        reviewed.predecessor(state, &prior)?;
        #[cfg(target_os = "linux")]
        if pending.unit.as_deref() != Some(linux_service_definition(state, &prior)?.as_bytes()) {
            return Err("ARM64 recovery unit does not match the verified predecessor".into());
        }
    } else if pending.predecessor.is_some() || pending.unit.is_some() {
        return Err("inconsistent ARM64 first-install recovery marker".into());
    }
    restore(state, &pending)
}

#[cfg(target_os = "linux")]
pub(super) fn commit(
    state: &Path,
    next: &Installation,
    prior: Option<&Installation>,
) -> Result<(), String> {
    let selector = prior_file(&state.join(SELECTOR), 64 * 1024)?;
    let unit = prior_file(&state.join(UNIT), 64 * 1024)?;
    if selector.is_some() != prior.is_some() || unit.is_some() != prior.is_some() {
        return Err("ARM64 selector/unit predecessor is incomplete; refusing replacement".into());
    }
    if let Some(prior) = prior {
        if unit.as_deref() != Some(linux_service_definition(state, prior)?.as_bytes()) {
            return Err("previous ARM64 service unit is not the exact reviewed predecessor; refusing replacement".into());
        }
    }
    let next_unit = linux_service_definition(state, next)?;
    let pending = Pending {
        predecessor: prior.map(|p| p.release_bundle_sha256.clone()),
        requested: next.release_bundle_sha256.clone(),
        selector,
        unit,
    };
    write_json_atomic(&state.join(MARKER), &pending)?;
    let result = write_bytes_atomic(&state.join(UNIT), next_unit.as_bytes())
        .and_then(|()| write_json_atomic(&state.join(SELECTOR), next));
    match result {
        Ok(()) => clear(state),
        Err(error) => match restore(state, &pending) {
            Ok(()) => Err(format!("ARM64 installation refused; predecessor restored: {error}")),
            Err(recovery) => Err(format!("ARM64 installation fenced; manual reviewed predecessor recovery needed: {error}; {recovery}")),
        },
    }
}
#[cfg(not(target_os = "linux"))]
pub(super) fn commit(
    _state: &Path,
    _next: &Installation,
    _prior: Option<&Installation>,
) -> Result<(), String> {
    Err("reviewed ARM64 installer requires Linux".into())
}

#[cfg(all(test, target_os = "linux"))]
#[path = "arm_release/tests.rs"]
mod tests;
