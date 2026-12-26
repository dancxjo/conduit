//! Native reviewed Noble ARM64 build Host identity. No installation here.
//! A standard Ubuntu-24.04 ARM runner can prove compatibility directly
//! rather than masquerading as an x86 cross toolchain.
use super::{
    abi,
    sdk::{configure_compiler, hash_file, native_bytes, observe, sanitized, RustToolchain},
};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};

const OS: &str = "/etc/os-release";
const PORTS: &str = "ports.ubuntu.com_ubuntu-ports";
const SUITES: &[&str] = &["noble", "noble-updates", "noble-security"];
const MAX_INDEX_BYTES: u64 = 2 * 1024 * 1024;
const GPGV: &str = "/usr/bin/gpgv";
const KEYRING: &str = "/usr/share/keyrings/ubuntu-archive-keyring.gpg";

#[derive(PartialEq, Eq)]
pub(super) struct SignedIndex {
    source_name: String,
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
    gpgv: PathBuf,
    gpgv_digest: String,
    index_root: PathBuf,
    libc_floor: (u32, u32, u32),
    loader: PathBuf,
    pub(super) indices: Vec<SignedIndex>,
    pub(super) rust: RustToolchain,
}

impl Noble {
    pub(super) fn review(index_root: &Path) -> Result<Self, Box<dyn std::error::Error>> {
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
        let gpgv = Path::new(GPGV).canonicalize()?;
        package_owner(&gpgv, &packages)?;
        let gpgv_digest = hash_file(&gpgv)?;
        let index_root = canonical_index_directory(index_root)?;
        let indices = signed_indices(&index_root, &gpgv)?;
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
            gpgv,
            gpgv_digest,
            index_root,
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
            || hash_file(&self.gpgv)? != self.gpgv_digest
        {
            return Err(
                "native reviewed Noble package/toolchain identity changed during preparation"
                    .into(),
            );
        }
        if signed_indices(&self.index_root, &self.gpgv)? != self.indices {
            return Err("verified Ubuntu signed index changed during preparation".into());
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
            "gpgv":self.gpgv,"gpgv_sha256":self.gpgv_digest,"gpgv_package_owner":self.package_owner(&self.gpgv)?,
            "signed_index_source":"ports.ubuntu.com/ubuntu-ports",
            "signed_index_custody":"explicit-private-reviewed-directory",
            "verified_signed_indices":self.indices.iter().map(|index| serde_json::json!({"artifact":index.release_name,"source_filename":index.source_name,"sha256":index.sha256})).collect::<Vec<_>>(),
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

fn index_name(suite: &str) -> String {
    format!("{PORTS}_dists_{suite}_InRelease")
}

fn canonical_index_directory(root: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    if !root.is_absolute()
        || root.parent().is_none()
        || root.canonicalize()? != root
        || !fs::symlink_metadata(root)?.is_dir()
        || root.starts_with(Path::new("/var/lib/apt/lists"))
    {
        return Err("native ARM64 signed apt indices require an explicit absolute canonical private directory (not global apt lists)".into());
    }
    Ok(root.to_path_buf())
}

// The producer transfers only these three raw InRelease files out of its
// isolated signed APT acquisition. No suffix matching or global fallback.
fn signed_index_paths(root: &Path) -> Result<Vec<(String, PathBuf)>, Box<dyn std::error::Error>> {
    let root = canonical_index_directory(root)?;
    let expected = SUITES
        .iter()
        .map(|suite| (index_name(suite), root.join(index_name(suite))))
        .collect::<Vec<_>>();
    let mut count = 0;
    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() || !expected.iter().any(|(_, path)| *path == entry.path())
        {
            return Err(
                "unexpected or nonregular file in private Ubuntu ports signed-index directory"
                    .into(),
            );
        }
        count += 1;
    }
    if count != expected.len() {
        return Err("missing Ubuntu ports Noble signed indices; acquire all three through verified preparation first".into());
    }
    Ok(expected)
}

fn read_signed_index(path: &Path) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_INDEX_BYTES {
        return Err("signed Ubuntu InRelease violates regular-file/finite byte bound".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_INDEX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 != metadata.len() {
        return Err("signed Ubuntu InRelease extent changed during read".into());
    }
    Ok(bytes)
}

fn require_signed_payload(bytes: &[u8], suite: &str) -> Result<(), Box<dyn std::error::Error>> {
    let text = std::str::from_utf8(bytes)?;
    if !text.starts_with("-----BEGIN PGP SIGNED MESSAGE-----") {
        return Err("missing signed Ubuntu InRelease envelope".into());
    }
    for (key, value) in [
        ("Origin: ", "Ubuntu"),
        ("Suite: ", suite),
        ("Codename: ", "noble"),
    ] {
        let mut matches = text.lines().filter_map(|line| line.strip_prefix(key));
        if matches.next() != Some(value) || matches.next().is_some() {
            return Err(
                format!("wrong/ambiguous Ubuntu signed metadata identity: {suite} {key}").into(),
            );
        }
    }
    let mut arches = text
        .lines()
        .filter_map(|line| line.strip_prefix("Architectures: "));
    if !arches
        .next()
        .is_some_and(|value| value.split_whitespace().any(|arch| arch == "arm64"))
        || arches.next().is_some()
    {
        return Err("Ubuntu ports signed metadata does not explicitly name arm64".into());
    }
    Ok(())
}

fn signed_indices(
    root: &Path,
    gpgv: &Path,
) -> Result<Vec<SignedIndex>, Box<dyn std::error::Error>> {
    let paths = signed_index_paths(root)?;
    let mut result = Vec::with_capacity(SUITES.len());
    for (suite, (source_name, path)) in SUITES.iter().zip(paths) {
        let bytes = read_signed_index(&path)?;
        require_signed_payload(&bytes, suite)?;
        let digest = format!("sha256:{:x}", Sha256::digest(&bytes));
        let verification = Command::new(gpgv)
            .env_clear()
            .env("LC_ALL", "C")
            .args(["--keyring", KEYRING])
            .arg(&path)
            .status()?;
        if !verification.success() || read_signed_index(&path)? != bytes {
            return Err(format!(
                "Ubuntu archive signature/identity verification refused for {suite}"
            )
            .into());
        }
        result.push(SignedIndex {
            sha256: digest,
            source_name,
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

    #[test]
    fn exact_private_ports_paths_refuse_global_missing_substitute_and_extra_metadata() {
        let root = std::env::temp_dir().join(format!(
            "conduit-native-index-fixture-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        assert!(canonical_index_directory(Path::new("relative-indices")).is_err());
        assert!(canonical_index_directory(Path::new("/var/lib/apt/lists")).is_err());
        assert!(signed_index_paths(&root).is_err());
        for suite in SUITES {
            fs::write(root.join(index_name(suite)), b"fixture only").unwrap();
        }
        let observed = signed_index_paths(&root).unwrap();
        assert_eq!(
            observed
                .into_iter()
                .map(|(name, _)| name)
                .collect::<Vec<_>>(),
            SUITES
                .iter()
                .map(|suite| index_name(suite))
                .collect::<Vec<_>>()
        );
        let expected = root.join(index_name("noble-security"));
        let substitute = root.join("archive.ubuntu.com_ubuntu_dists_noble-security_InRelease");
        fs::rename(&expected, &substitute).unwrap();
        assert!(signed_index_paths(&root).is_err());
        fs::rename(&substitute, &expected).unwrap();
        fs::write(&substitute, b"other mirror").unwrap();
        assert!(signed_index_paths(&root).is_err());
        fs::remove_file(&substitute).unwrap();
        #[cfg(unix)]
        {
            fs::remove_file(&expected).unwrap();
            std::os::unix::fs::symlink(root.join(index_name("noble")), &expected).unwrap();
            assert!(signed_index_paths(&root).is_err());
            assert!(read_signed_index(&expected).is_err());
            fs::remove_file(&expected).unwrap();
            fs::write(&expected, b"fixture only").unwrap();
        }
        fs::File::options()
            .write(true)
            .open(&expected)
            .unwrap()
            .set_len(MAX_INDEX_BYTES + 1)
            .unwrap();
        assert!(read_signed_index(&expected).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn signed_payload_shape_requires_exact_unique_ubuntu_arm64_suite() {
        // Metadata shape only; the real path additionally requires gpgv using
        // the installed Ubuntu archive keyring, never this unsigned fixture.
        let good = "-----BEGIN PGP SIGNED MESSAGE-----\nHash: SHA256\n\nOrigin: Ubuntu\nSuite: noble-updates\nCodename: noble\nArchitectures: arm64 armhf\n";
        assert!(require_signed_payload(good.as_bytes(), "noble-updates").is_ok());
        for bad in [
            good.replace("Ubuntu", "Other"),
            good.replace("noble-updates", "noble-security"),
            good.replace("Codename: noble", "Codename: oracular"),
            good.replace("arm64 armhf", "amd64"),
            format!("{good}Origin: Ubuntu\n"),
        ] {
            assert!(require_signed_payload(bad.as_bytes(), "noble-updates").is_err());
        }
    }
}
