//! Exact release, loader ABI and board profile checks.
use super::*;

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
pub(super) fn git_sha(value: &str) -> bool {
    value.len() == 40
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub(super) fn validate_basis(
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
    check_elf(root)
}

pub(super) fn check_elf(root: &Path) -> Result<(), String> {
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
