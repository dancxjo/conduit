//! Exact hosted Linux ARM64 prerequisite for the reviewed Pi3B+/Pi5 profiles.
//! The same ABI check applies to native Noble or an explicitly pinned cross
//! SDK. Neither a sealed artifact nor its local receipt is target execution,
//! installed equipment, Body membership, installer rollback or publication.
use super::{abi, native, noble, sdk, *};

const TARGET: &str = "aarch64-unknown-linux-gnu";
const PRODUCT: &str = "conduit-linux-aarch64";
const RECEIPT: &str = "linux-aarch64-build.json";
const MACHINES: &[&str] = &[
    "raspberry-pi-3-model-b-plus-rev-1.3",
    "raspberry-pi-5-model-b-rev-1.1-8gb",
];

enum Reviewed {
    Native(noble::Noble),
    Cross(sdk::Sdk),
}
impl Reviewed {
    fn select(
        root: Option<&Path>,
        pin: Option<&str>,
        native_apt_lists: Option<&Path>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        match (root, pin, native_apt_lists) {
            (Some(_), _, Some(_)) => Err("native AArch64 apt metadata cannot be combined with cross SDK selection".into()),
            (None, Some(_), _) => Err("--aarch64-sdk-sha256 requires --aarch64-sdk".into()),
            (Some(root), pin, None) => Ok(Self::Cross(sdk::Sdk::review(root, pin)?)),
            (None, None, Some(indices)) => Ok(Self::Native(noble::Noble::review(indices)?)),
            (None, None, None) => Err("native AArch64 release requires --aarch64-native-apt-lists with fresh privately acquired signed Ubuntu ports metadata".into()),
        }
    }
    fn cargo(&self) -> &Path {
        match self {
            Self::Native(noble) => &noble.rust.cargo,
            Self::Cross(sdk) => &sdk.rust.cargo,
        }
    }
    fn configure(&self, command: &mut Command) {
        match self {
            Self::Native(noble) => noble.configure(command),
            Self::Cross(sdk) => sdk.configure(command),
        }
    }
    fn require_unchanged(&self) -> Result<(), Box<dyn std::error::Error>> {
        match self {
            Self::Native(noble) => noble.require_unchanged(),
            Self::Cross(sdk) => sdk.require_unchanged(),
        }
    }
    fn identity(&self) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
        match self {
            Self::Native(noble) => noble.identity(),
            Self::Cross(sdk) => {
                Ok(serde_json::json!({"build_host":"reviewed-cross-sdk","sdk":sdk.identity()?}))
            }
        }
    }
    fn dependency(&self, name: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
        match self {
            Self::Native(noble) => noble.dependency(name),
            Self::Cross(sdk) => sdk.dependency(name),
        }
    }
    fn loader(&self) -> &Path {
        match self {
            Self::Native(noble) => noble.loader(),
            Self::Cross(sdk) => sdk.loader(),
        }
    }
    fn runtime_identity(
        &self,
        path: &Path,
    ) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
        let sha256 = sdk::hash_file(path)?;
        match self {
            Self::Native(noble) => Ok(
                serde_json::json!({"installed_path":path,"package_owner":noble.package_owner(path)?,"sha256":sha256}),
            ),
            Self::Cross(sdk) => {
                Ok(serde_json::json!({"sdk_path":sdk.relative(path)?,"sha256":sha256}))
            }
        }
    }
    fn indices(&self) -> &[noble::SignedIndex] {
        match self {
            Self::Native(noble) => &noble.indices,
            Self::Cross(_) => &[],
        }
    }
}

fn source_tree(identity: &str) -> Result<String, Box<dyn std::error::Error>> {
    let commit = sdk::observe(Command::new("git").args(["rev-parse", "HEAD"]))?;
    if commit != identity {
        return Err("AArch64 release requires exact current source commit identity".into());
    }
    let status = Command::new("git")
        .args(["status", "--porcelain", "--untracked-files=no"])
        .output()?;
    if !status.status.success() || !status.stdout.is_empty() || !status.stderr.is_empty() {
        return Err("AArch64 release requires unchanged tracked source".into());
    }
    sdk::observe(Command::new("git").args(["rev-parse", "HEAD^{tree}"]))
}

struct Profile {
    target_id: String,
    source_name: String,
    image_name: String,
    source: Vec<u8>,
    image: Vec<u8>,
    identity: serde_json::Value,
}
fn profiles(source_identity: &str) -> Result<Vec<Profile>, Box<dyn std::error::Error>> {
    MACHINES.iter().map(|machine| {
        let target_id = format!("std/aarch64/{machine}");
        let source_name = format!("{machine}-aarch64-linux.host.conduit");
        let image_name = format!("{machine}-aarch64-linux.image.json");
        let source_path = Path::new("targets/std/profiles").join(&source_name);
        let source = fs::read(&source_path)?;
        let (resolved, image) = crate::host_profile_image::resolve_profile(&source_path, source_identity.into())?;
        if resolved.manifest.target != target_id {
            return Err("reviewed AArch64 profile resolved to another target".into());
        }
        let identity = serde_json::json!({
            "target_id":target_id,"profile_id":resolved.manifest.profile_id,"build_id":resolved.manifest.build_id,
            "source_configuration_id":resolved.manifest.source_configuration_id,
            "profile_artifact":source_name,"profile_sha256":format!("sha256:{:x}",Sha256::digest(&source)),
            "image_artifact":image_name,"image_sha256":format!("sha256:{:x}",Sha256::digest(&image)),
        });
        Ok(Profile {target_id, source_name, image_name, source, image, identity})
    }).collect()
}

pub(super) fn build_aarch64(
    output: &Path,
    source_identity: &str,
    native_display: bool,
    sdk_root: Option<&Path>,
    sdk_pin: Option<&str>,
    native_apt_lists: Option<&Path>,
) -> Result<(), Box<dyn std::error::Error>> {
    if output.exists() {
        return Err(
            "AArch64 ABI release requires fresh output; no stale manifests overwritten".into(),
        );
    }
    let tree = source_tree(source_identity)?;
    let reviewed = Reviewed::select(sdk_root, sdk_pin, native_apt_lists)?;
    let profiles = profiles(source_identity)?;
    let mut command = Command::new(reviewed.cargo());
    command.args([
        "build",
        "--locked",
        "--release",
        "--config",
        "profile.release.lto=\"thin\"",
        "-p",
        "conduit",
        "--target",
        TARGET,
    ]);
    reviewed.configure(&mut command);
    let selected_sdl = if native_display {
        let runtime = reviewed.dependency("libSDL2-2.0.so.0")?;
        abi::inspect(&sdk::native_bytes(&runtime)?)?.require_library("libSDL2-2.0.so.0", None)?;
        let digest = sdk::hash_file(&runtime)?;
        let target = std::env::var_os("CARGO_TARGET_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("target"));
        let directory = target
            .join("host-release-sdl")
            .join(TARGET)
            .join(digest.trim_start_matches("sha256:"));
        native::alias(&runtime, Some(TARGET), &directory)?;
        command
            .args(["--features", "native-display"])
            .env("LIBRARY_PATH", directory.canonicalize()?);
        Some((runtime, digest))
    } else {
        None
    };
    require_success(&mut command, "compile reviewed AArch64 Linux Host")?;
    reviewed.require_unchanged()?;
    if source_tree(source_identity)? != tree {
        return Err("AArch64 source tree changed during preparation".into());
    }
    if let Some((path, digest)) = selected_sdl.as_ref() {
        if sdk::hash_file(path)? != *digest {
            return Err("selected SDL Runtime changed during build".into());
        }
    }

    // No output directory or target manifest is written before actual ABI
    // validation of the built executable and selected direct SDK libraries.
    let artifact = cargo_release_artifact(Some(TARGET), "conduit");
    let bytes = sdk::native_bytes(&artifact)?;
    let artifact_digest = format!("sha256:{:x}", Sha256::digest(&bytes));
    let artifact_bytes = bytes.len();
    let imports = abi::inspect(&bytes)?;
    drop(bytes);
    let highest = imports.require_product(native_display)?;
    let mut dependencies = Vec::new();
    for name in &imports.needed {
        let path = reviewed.dependency(name)?;
        let library = abi::inspect(&sdk::native_bytes(&path)?)?;
        library.require_library(name, imports.needs.get(name))?;
        if name == "libSDL2-2.0.so.0" {
            if let Some((selected, digest)) = selected_sdl.as_ref() {
                if &path != selected || sdk::hash_file(&path)? != *digest {
                    return Err("linked SDL dependency differs from selected SDK runtime".into());
                }
            }
        }
        dependencies.push(serde_json::json!({
            "soname":name,"selected_library":reviewed.runtime_identity(&path)?,
            "required_versions":imports.needs.get(name).cloned().unwrap_or_default(),
        }));
    }
    abi::inspect(&sdk::native_bytes(reviewed.loader())?)?
        .require_library("ld-linux-aarch64.so.1", None)?;
    let receipt = serde_json::json!({
        "schema":"conduit.release/hosted-linux-aarch64-abi@1",
        "source_identity":source_identity,"source_tree":tree,"target":TARGET,
        "native_display":native_display,
        "artifact":{"path":PRODUCT,"bytes":artifact_bytes,"sha256":artifact_digest},
        "abi":{"elf_class":64,"elf_machine":183,"interpreter":abi::INTERPRETER,
            "declared_maximum_imported_glibc":"2.39",
            "highest_imported_glibc":format!("{}.{}.{}",highest.0,highest.1,highest.2),
            "direct_dependencies":dependencies,"selected_loader":reviewed.runtime_identity(reviewed.loader())?},
        "toolchain":reviewed.identity()?,
        "profiles":profiles.iter().map(|p| &p.identity).collect::<Vec<_>>(),
        "target_execution_proved":false,"deployed_equipment_proved":false,
        "transitive_installed_runtime_proved":false,
    });

    fs::create_dir(output)?;
    copy(&artifact, &output.join(PRODUCT))?;
    if sha256_file(&output.join(PRODUCT))? != artifact_digest {
        return Err("AArch64 artifact bytes changed before seal".into());
    }
    fs::write(output.join(RECEIPT), serde_json::to_vec_pretty(&receipt)?)?;
    for name in [
        "install-linux-aarch64.sh",
        "install-linux-aarch64.py",
        "install-linux-aarch64.md",
    ] {
        copy(
            Path::new("products/conduit/install").join(name),
            &output.join(name),
        )?;
    }
    for index in reviewed.indices() {
        copy(&index.path, &output.join(&index.release_name))?;
        if sha256_file(&output.join(&index.release_name))? != index.sha256 {
            return Err("verified apt index changed before seal".into());
        }
    }
    for profile in &profiles {
        fs::write(output.join(&profile.source_name), &profile.source)?;
        fs::write(output.join(&profile.image_name), &profile.image)?;
    }
    for (machine, profile) in MACHINES.iter().zip(&profiles) {
        let mut files = vec![
            (PRODUCT, "application/vnd.conduit.host+executable"),
            (RECEIPT, "application/json"),
            ("install-linux-aarch64.sh", "application/x-sh"),
            ("install-linux-aarch64.py", "text/x-python"),
            ("install-linux-aarch64.md", "text/markdown"),
            (profile.source_name.as_str(), "text/plain"),
            (profile.image_name.as_str(), "application/json"),
        ];
        files.extend(
            reviewed
                .indices()
                .iter()
                .map(|index| (index.release_name.as_str(), "application/octet-stream")),
        );
        seal(
            output,
            &format!("linux-aarch64-{machine}.json"),
            &profile.target_id,
            "conduit-host-raspberry-pi@1",
            "native-bundle",
            "conduit-host-raspberry-pi/build-raspios-native@1",
            "conduit-host-raspberry-pi/install-raspios-package@1",
            source_identity,
            &files,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_unselected_sdk_pin_before_build_or_release() {
        assert!(Reviewed::select(None, Some("sha256:unproved"), None).is_err());
        assert!(Reviewed::select(None, None, None).is_err());
        assert!(Reviewed::select(
            Some(Path::new("/unselected-sdk")),
            None,
            Some(Path::new("/unselected-indices"))
        )
        .is_err());
    }
}
