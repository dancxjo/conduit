//! Native reviewed Noble ARM64 build Host identity. No installation here.
//! A standard Ubuntu-24.04 ARM runner can prove compatibility directly
//! rather than masquerading as an x86 cross toolchain.
use super::{
    abi,
    sdk::{configure_compiler, hash_file, native_bytes, observe, sanitized, RustToolchain},
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const OS: &str = "/etc/os-release";
const LISTS: &str = "/var/lib/apt/lists";
const KEYRING: &str = "/usr/share/keyrings/ubuntu-archive-keyring.gpg";

pub(super) struct SignedIndex {
    pub(super) path: PathBuf,
    pub(super) release_name: String,
    pub(super) sha256: String,
}
pub(super) struct Noble {
    compiler: PathBuf,
    cxx: PathBuf,
    ar: PathBuf,
    compiler_digest: String,
    cxx_digest: String,
    ar_digest: String,
    compiler_version: String,
    cxx_version: String,
    ar_version: String,
    os_digest: String,
    packages: BTreeMap<String, (String, String)>,
    keyring_digest: String,
    libc_floor: (u32, u32, u32),
    loader: PathBuf,
    pub(super) indices: Vec<SignedIndex>,
    pub(super) rust: RustToolchain,
}

impl Noble {
    pub(super) fn review() -> Result<Self, Box<dyn std::error::Error>> {
        if !cfg!(all(target_os = "linux", target_arch = "aarch64")) {
            return Err(
                "native reviewed Noble AArch64 release requires an actual Linux aarch64 build Host"
                    .into(),
            );
        }
        require_noble(&fs::read_to_string(OS)?)?;
        if observe(Command::new("dpkg").arg("--print-architecture"))? != "arm64" {
            return Err("native build package architecture is not arm64".into());
        }
        let os_digest = hash_file(Path::new(OS))?;
        let packages = package_inventory()?;
        let compiler = Path::new("/usr/bin/gcc").canonicalize()?;
        let cxx = Path::new("/usr/bin/g++").canonicalize()?;
        let ar = Path::new("/usr/bin/ar").canonicalize()?;
        for tool in [&compiler, &cxx] {
            if observe(Command::new(tool).arg("-dumpmachine"))? != "aarch64-linux-gnu" {
                return Err("native Noble compiler does not target AArch64 Linux GNU".into());
            }
            // GCC reports an empty string for its ordinary native '/' root.
            let mut command = Command::new(tool);
            command.arg("-print-sysroot");
            sanitized(&mut command);
            let output = command.output()?;
            if !output.status.success()
                || !output.stderr.is_empty()
                || !matches!(String::from_utf8(output.stdout)?.trim(), "" | "/")
            {
                return Err("native compiler selects an unexpected cross sysroot".into());
            }
        }
        for tool in [&compiler, &cxx, &ar] {
            package_owner(tool, &packages)?;
        }
        package_owner(Path::new(KEYRING), &packages)?;
        let compiler_digest = hash_file(&compiler)?;
        let cxx_digest = hash_file(&cxx)?;
        let ar_digest = hash_file(&ar)?;
        let compiler_version = observe(Command::new(&compiler).arg("--version"))?;
        let cxx_version = observe(Command::new(&cxx).arg("--version"))?;
        let ar_version = observe(Command::new(&ar).arg("--version"))?;
        let libc = native_library(&compiler, "libc.so.6", &packages)?;
        let libc_floor = abi::inspect(&native_bytes(&libc)?)?.require_libc_floor()?;
        // The reviewed common native build image is Noble, not another
        // distribution with coincidentally compatible imported symbols.
        if libc_floor != abi::GLIBC_FLOOR {
            return Err("native Noble requires actual libc numeric export floor 2.39".into());
        }
        let loader = native_library(&compiler, "ld-linux-aarch64.so.1", &packages)?;
        abi::inspect(&native_bytes(&loader)?)?.require_library("ld-linux-aarch64.so.1", None)?;
        let keyring_digest = hash_file(Path::new(KEYRING))?;
        let indices = signed_indices()?;
        let rust = RustToolchain::review()?;
        Ok(Self {
            compiler,
            cxx,
            ar,
            compiler_digest,
            cxx_digest,
            ar_digest,
            compiler_version,
            cxx_version,
            ar_version,
            os_digest,
            packages,
            keyring_digest,
            libc_floor,
            loader,
            indices,
            rust,
        })
    }

    pub(super) fn dependency(&self, name: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
        native_library(&self.compiler, name, &self.packages)
    }
    pub(super) fn loader(&self) -> &Path {
        &self.loader
    }
    pub(super) fn configure(&self, command: &mut Command) {
        configure_compiler(command, &self.compiler, &self.cxx, &self.ar, &self.rust);
    }
    pub(super) fn require_unchanged(&self) -> Result<(), Box<dyn std::error::Error>> {
        if package_inventory()? != self.packages
            || hash_file(Path::new(OS))? != self.os_digest
            || hash_file(&self.compiler)? != self.compiler_digest
            || hash_file(&self.cxx)? != self.cxx_digest
            || hash_file(&self.ar)? != self.ar_digest
            || hash_file(Path::new(KEYRING))? != self.keyring_digest
        {
            return Err(
                "native reviewed Noble package/toolchain identity changed during preparation"
                    .into(),
            );
        }
        for index in &self.indices {
            if hash_file(&index.path)? != index.sha256 {
                return Err("verified Ubuntu signed index changed during preparation".into());
            }
        }
        self.rust.require_unchanged()
    }
    pub(super) fn package_owner(&self, path: &Path) -> Result<String, Box<dyn std::error::Error>> {
        package_owner(path, &self.packages)
    }
    pub(super) fn identity(&self) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
        Ok(serde_json::json!({
            "build_host":"native-ubuntu-24.04-arm64","os_release_sha256":self.os_digest,
            "package_architecture":"arm64","compiler_target":"aarch64-linux-gnu","compiler_sysroot":"/",
            "compiler_package_owner":self.package_owner(&self.compiler)?,
            "cxx_package_owner":self.package_owner(&self.cxx)?,
            "ar_package_owner":self.package_owner(&self.ar)?,
            "ubuntu_archive_keyring_package_owner":self.package_owner(Path::new(KEYRING))?,
            "compiler":self.compiler,"compiler_sha256":self.compiler_digest,"compiler_version":self.compiler_version,
            "cxx":self.cxx,"cxx_sha256":self.cxx_digest,"cxx_version":self.cxx_version,
            "ar":self.ar,"ar_sha256":self.ar_digest,"ar_version":self.ar_version,
            "installed_package_identities":self.packages,
            "ubuntu_archive_keyring_sha256":self.keyring_digest,
            "verified_signed_indices":self.indices.iter().map(|index| serde_json::json!({"artifact":index.release_name,"sha256":index.sha256})).collect::<Vec<_>>(),
            "complete_deb_closure_retained":false,
            "native_libc_highest_numeric_glibc_definition":format!("{}.{}.{}",self.libc_floor.0,self.libc_floor.1,self.libc_floor.2),
            "rust":self.rust.identity(),
        }))
    }
}

fn require_noble(text: &str) -> Result<(), String> {
    for (key, expected) in [
        ("ID", "ubuntu"),
        ("VERSION_ID", "24.04"),
        ("VERSION_CODENAME", "noble"),
    ] {
        let prefix = format!("{key}=");
        let mut values = text.lines().filter_map(|line| line.strip_prefix(&prefix));
        if !values
            .next()
            .is_some_and(|value| value.trim_matches('"') == expected)
            || values.next().is_some()
        {
            return Err(format!(
                "expected actual reviewed Ubuntu Noble OS field {key}={expected}"
            ));
        }
    }
    Ok(())
}

fn package_inventory() -> Result<BTreeMap<String, (String, String)>, Box<dyn std::error::Error>> {
    let output = observe(Command::new("dpkg-query").args([
        "-W",
        "-f=${binary:Package}\t${Version}\t${Architecture}\t${db:Status-Abbrev}\n",
    ]))?;
    let mut installed = BTreeMap::new();
    for line in output.lines() {
        let fields: Vec<_> = line.split('\t').collect();
        if fields.len() != 4 || fields[..3].iter().any(|field| field.is_empty()) {
            return Err("malformed native package inventory".into());
        }
        if fields[3].starts_with("ii")
            && installed
                .insert(
                    fields[0].to_owned(),
                    (fields[1].to_owned(), fields[2].to_owned()),
                )
                .is_some()
        {
            return Err("duplicate native installed package identity".into());
        }
    }
    if !installed
        .get("libc6:arm64")
        .or_else(|| installed.get("libc6"))
        .is_some_and(|(version, arch)| version.starts_with("2.39-") && arch == "arm64")
    {
        return Err("Noble installed arm64 libc6 package version is not 2.39".into());
    }
    Ok(installed)
}

fn package_owner(
    path: &Path,
    packages: &BTreeMap<String, (String, String)>,
) -> Result<String, Box<dyn std::error::Error>> {
    let alternate = path
        .strip_prefix("/usr")
        .ok()
        .map(|rest| Path::new("/").join(rest));
    // The installed database can list pre-usrmerge names for real /usr paths.
    for candidate in std::iter::once(path.to_path_buf()).chain(alternate) {
        let candidate_text = candidate.to_str().ok_or("non-UTF8 native package path")?;
        if let Ok(text) = observe(Command::new("dpkg-query").arg("-S").arg(&candidate)) {
            let exact = text
                .lines()
                .filter_map(|line| line.split_once(": "))
                .filter(|(_, name)| *name == candidate_text)
                .map(|(owner, _)| owner)
                .collect::<Vec<_>>();
            if exact.len() == 1 && packages.contains_key(exact[0]) {
                return Ok(exact[0].to_owned());
            }
        }
    }
    Err(format!(
        "native target input has no exact installed package owner: {}",
        path.display()
    )
    .into())
}

fn native_library(
    compiler: &Path,
    name: &str,
    packages: &BTreeMap<String, (String, String)>,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let reported = PathBuf::from(observe(
        Command::new(compiler).arg(format!("-print-file-name={name}")),
    )?);
    if !reported.is_absolute() {
        return Err(format!("native Noble dependency unavailable: {name}").into());
    }
    let path = reported.canonicalize()?;
    let system = Path::new("/usr/lib/aarch64-linux-gnu").canonicalize()?;
    if !path.starts_with(system) || !path.is_file() {
        return Err("native dependency escaped reviewed arm64 system libraries".into());
    }
    package_owner(&path, packages)?;
    Ok(path)
}

fn signed_indices() -> Result<Vec<SignedIndex>, Box<dyn std::error::Error>> {
    let mut result = Vec::new();
    for suite in ["noble", "noble-updates", "noble-security"] {
        let ending = format!("_dists_{suite}_InRelease");
        let mut paths = Vec::new();
        for entry in fs::read_dir(LISTS)? {
            let path = entry?.path();
            if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(&ending))
            {
                paths.push(path);
            }
        }
        if paths.len() != 1 {
            return Err(format!("missing/ambiguous signed Ubuntu apt metadata for {suite}; acquire through verified normal preparation first").into());
        }
        let path = paths.remove(0);
        let digest = hash_file(&path)?;
        let metadata = fs::read_to_string(&path)?;
        if !metadata.starts_with("-----BEGIN PGP SIGNED MESSAGE-----")
            || !metadata.lines().any(|line| line == "Origin: Ubuntu")
            || !metadata
                .lines()
                .any(|line| line == format!("Suite: {suite}"))
            || !metadata.lines().any(|line| line == "Codename: noble")
        {
            return Err(format!("wrong Ubuntu signed metadata identity: {suite}").into());
        }
        let verification = Command::new("gpgv")
            .args(["--keyring", KEYRING])
            .arg(&path)
            .status()?;
        if !verification.success() || hash_file(&path)? != digest {
            return Err(format!(
                "Ubuntu archive signature/identity verification refused for {suite}"
            )
            .into());
        }
        result.push(SignedIndex {
            sha256: digest,
            path,
            release_name: format!("linux-aarch64-{suite}.InRelease"),
        });
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_native_noble_identity_rejects_other_and_ambiguous_distributions() {
        let good = "ID=ubuntu\nVERSION_ID=\"24.04\"\nVERSION_CODENAME=noble\n";
        assert!(require_noble(good).is_ok());
        assert!(require_noble(&good.replace("24.04", "26.10")).is_err());
        assert!(require_noble(&good.replace("ubuntu", "debian")).is_err());
        assert!(require_noble(&format!("{good}ID=ubuntu\n")).is_err());
    }
}
