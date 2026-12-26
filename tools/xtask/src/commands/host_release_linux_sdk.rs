//! Reviewed, already staged AArch64 SDK. The release command never downloads
//! or installs it; a supplied pin describes exact, contained contents.
use super::{abi, MAXIMUM_NATIVE_FILE_BYTES};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};

pub(super) struct Sdk {
    root: PathBuf,
    digest: String,
    pub(super) compiler: PathBuf,
    cxx: PathBuf,
    ar: PathBuf,
    sysroot: PathBuf,
    compiler_version: String,
    cxx_version: String,
    ar_version: String,
    libc_floor: (u32, u32, u32),
    loader: PathBuf,
    pub(super) rust: RustToolchain,
}

impl Sdk {
    pub(super) fn review(
        root: &Path,
        pin: Option<&str>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        if !cfg!(target_os = "linux") || !root.is_absolute() {
            return Err("reviewed AArch64 SDK requires an absolute directory on Linux".into());
        }
        let root = root.canonicalize()?;
        if !root.is_dir() || root.parent().is_none() {
            return Err("AArch64 SDK must be a dedicated directory, not the system root".into());
        }
        let compiler = contained_file(&root, &root.join("bin/aarch64-linux-gnu-gcc"))?;
        let cxx = contained_file(&root, &root.join("bin/aarch64-linux-gnu-g++"))?;
        let ar = contained_file(&root, &root.join("bin/aarch64-linux-gnu-ar"))?;
        let sysroot = root.join("sysroot").canonicalize()?;
        if !sysroot.is_dir() || !sysroot.starts_with(&root) || sysroot == root {
            return Err("SDK needs a distinct contained sysroot directory".into());
        }
        let digest = tree_digest(&root)?;
        if pin != Some(digest.as_str()) {
            return Err(format!("reviewed AArch64 SDK SHA256 pin absent/mismatch; observed {digest}. Verify SDK acquisition/package custody independently, then explicitly supply --aarch64-sdk-sha256.").into());
        }
        for tool in [&compiler, &cxx] {
            if observe(Command::new(tool).arg("-dumpmachine"))? != "aarch64-linux-gnu" {
                return Err("SDK compiler cross target is not aarch64-linux-gnu".into());
            }
            let reported = PathBuf::from(observe(Command::new(tool).arg("-print-sysroot"))?);
            if !reported.is_absolute() || reported.canonicalize()? != sysroot {
                return Err("SDK compiler does not select the exact reviewed sysroot".into());
            }
        }
        let libc = library(&root, &compiler, "libc.so.6")?;
        let libc_floor = abi::inspect(&native_bytes(&libc)?)?.require_libc_floor()?;
        let loader = library(&root, &compiler, "ld-linux-aarch64.so.1")?;
        abi::inspect(&native_bytes(&loader)?)?.require_library("ld-linux-aarch64.so.1", None)?;
        let compiler_version = observe(Command::new(&compiler).arg("--version"))?;
        let cxx_version = observe(Command::new(&cxx).arg("--version"))?;
        let ar_version = observe(Command::new(&ar).arg("--version"))?;

        let rust = RustToolchain::review()?;
        Ok(Self {
            root,
            digest,
            compiler,
            cxx,
            ar,
            sysroot,
            compiler_version,
            cxx_version,
            ar_version,
            libc_floor,
            loader,
            rust,
        })
    }

    pub(super) fn dependency(&self, name: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
        library(&self.root, &self.compiler, name)
    }

    pub(super) fn loader(&self) -> &Path {
        &self.loader
    }

    pub(super) fn configure(&self, command: &mut Command) {
        configure_compiler(command, &self.compiler, &self.cxx, &self.ar, &self.rust);
    }

    pub(super) fn require_unchanged(&self) -> Result<(), Box<dyn std::error::Error>> {
        if tree_digest(&self.root)? != self.digest {
            return Err("reviewed AArch64 SDK changed during preparation".into());
        }
        self.rust.require_unchanged()
    }

    pub(super) fn relative<'a>(
        &self,
        path: &'a Path,
    ) -> Result<&'a str, Box<dyn std::error::Error>> {
        path.strip_prefix(&self.root)?
            .to_str()
            .ok_or_else(|| "non-UTF8 SDK path".into())
    }

    pub(super) fn identity(&self) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
        Ok(serde_json::json!({
            "sdk_tree_sha256":self.digest,"sdk_tree_schema":"conduit.sdk-tree@1",
            "sysroot":self.relative(&self.sysroot)?,
            "compiler":self.relative(&self.compiler)?,"compiler_sha256":hash_file(&self.compiler)?,"compiler_version":self.compiler_version,
            "cxx":self.relative(&self.cxx)?,"cxx_sha256":hash_file(&self.cxx)?,"cxx_version":self.cxx_version,
            "ar":self.relative(&self.ar)?,"ar_sha256":hash_file(&self.ar)?,"ar_version":self.ar_version,
            "compiler_target":"aarch64-linux-gnu","rust_target":"aarch64-unknown-linux-gnu",
            "rust":self.rust.identity(),
            "sdk_libc_highest_numeric_glibc_definition":format!("{}.{}.{}",self.libc_floor.0,self.libc_floor.1,self.libc_floor.2),
        }))
    }
}

pub(super) struct RustToolchain {
    rustc: PathBuf,
    pub(super) cargo: PathBuf,
    version: String,
    rustc_digest: String,
    cargo_digest: String,
    target_stdlib: PathBuf,
    target_stdlib_digest: String,
}
impl RustToolchain {
    pub(super) fn review() -> Result<Self, Box<dyn std::error::Error>> {
        let version = observe(Command::new("rustc").args(["+1.98.1", "-vV"]))?;
        if !version.lines().any(|line| line == "release: 1.98.1") {
            return Err("unexpected selected Rust toolchain version".into());
        }
        let root = PathBuf::from(observe(
            Command::new("rustc").args(["+1.98.1", "--print", "sysroot"]),
        )?)
        .canonicalize()?;
        let rustc = contained_file(&root, &root.join("bin/rustc"))?;
        let cargo = contained_file(&root, &root.join("bin/cargo"))?;
        let target_stdlib = PathBuf::from(observe(Command::new(&rustc).args([
            "--target",
            "aarch64-unknown-linux-gnu",
            "--print",
            "target-libdir",
        ]))?)
        .canonicalize()?;
        if !target_stdlib.is_dir() || !target_stdlib.starts_with(&root) {
            return Err(
                "pinned Rust AArch64 stdlib is absent or outside the selected toolchain".into(),
            );
        }
        let rustc_digest = hash_file(&rustc)?;
        let cargo_digest = hash_file(&cargo)?;
        let target_stdlib_digest = tree_digest(&target_stdlib)?;
        Ok(Self {
            rustc,
            cargo,
            version,
            rustc_digest,
            cargo_digest,
            target_stdlib,
            target_stdlib_digest,
        })
    }
    pub(super) fn require_unchanged(&self) -> Result<(), Box<dyn std::error::Error>> {
        if hash_file(&self.rustc)? != self.rustc_digest
            || hash_file(&self.cargo)? != self.cargo_digest
            || tree_digest(&self.target_stdlib)? != self.target_stdlib_digest
        {
            return Err("selected Rust toolchain/target stdlib changed during preparation".into());
        }
        Ok(())
    }
    pub(super) fn identity(&self) -> serde_json::Value {
        serde_json::json!({"toolchain":"1.98.1","rustc_version":self.version,
            "rustc_sha256":self.rustc_digest,"cargo_sha256":self.cargo_digest,
            "target_stdlib_tree_sha256":self.target_stdlib_digest})
    }
}

pub(super) fn configure_compiler(
    command: &mut Command,
    compiler: &Path,
    cxx: &Path,
    ar: &Path,
    rust: &RustToolchain,
) {
    // Never inherit alternate linker searches or Rust wrappers/target flags.
    // Host tools are still ordinary Cargo inputs, not a hermetic worker image.
    sanitized(command);
    for key in [
        "RUSTFLAGS",
        "CARGO_ENCODED_RUSTFLAGS",
        "RUSTC_WRAPPER",
        "RUSTC_WORKSPACE_WRAPPER",
        "CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_RUSTFLAGS",
        "CFLAGS",
        "CXXFLAGS",
        "ARFLAGS",
        "TARGET_CC",
        "TARGET_CXX",
        "TARGET_AR",
        "CFLAGS_aarch64_unknown_linux_gnu",
        "CXXFLAGS_aarch64_unknown_linux_gnu",
        "CFLAGS_aarch64-unknown-linux-gnu",
        "CXXFLAGS_aarch64-unknown-linux-gnu",
    ] {
        command.env_remove(key);
    }
    command
        .env("RUSTC", &rust.rustc)
        .env("CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER", compiler);
    for (key, path) in [("CC", compiler), ("CXX", cxx), ("AR", ar)] {
        command
            .env(format!("{key}_aarch64_unknown_linux_gnu"), path)
            .env(format!("{key}_aarch64-unknown-linux-gnu"), path);
    }
}

pub(super) fn sanitized(command: &mut Command) {
    for key in [
        "GCC_EXEC_PREFIX",
        "COMPILER_PATH",
        "LIBRARY_PATH",
        "CPATH",
        "C_INCLUDE_PATH",
        "CPLUS_INCLUDE_PATH",
        "LD_PRELOAD",
        "LD_LIBRARY_PATH",
    ] {
        command.env_remove(key);
    }
    command.env("LC_ALL", "C");
}

pub(super) fn observe(command: &mut Command) -> Result<String, Box<dyn std::error::Error>> {
    sanitized(command);
    let output = command.output()?;
    if !output.status.success() || !output.stderr.is_empty() {
        return Err(format!(
            "reviewed tool observation refused: {:?}",
            command.get_program()
        )
        .into());
    }
    let text = String::from_utf8(output.stdout)?.trim().to_owned();
    if text.is_empty() {
        return Err("empty tool identity".into());
    }
    Ok(text)
}

fn library(
    root: &Path,
    compiler: &Path,
    name: &str,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let path = PathBuf::from(observe(
        Command::new(compiler).arg(format!("-print-file-name={name}")),
    )?);
    if !path.is_absolute() {
        return Err(format!("SDK lacks {name}; no host-library fallback").into());
    }
    contained_file(root, &path)
}

fn contained_file(root: &Path, path: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let actual = path.canonicalize()?;
    if !actual.starts_with(root) || !actual.is_file() {
        return Err(format!(
            "SDK/toolchain file escapes or is missing: {}",
            path.display()
        )
        .into());
    }
    Ok(actual)
}

pub(super) fn native_bytes(path: &Path) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let metadata = fs::metadata(path)?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAXIMUM_NATIVE_FILE_BYTES {
        return Err("ELF artifact violates existing finite native file bound".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAXIMUM_NATIVE_FILE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 != metadata.len() {
        return Err("ELF file extent changed during read".into());
    }
    Ok(bytes)
}

pub(super) fn hash_file(path: &Path) -> Result<String, Box<dyn std::error::Error>> {
    let mut hash = Sha256::new();
    let mut file = fs::File::open(path)?;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(format!("sha256:{:x}", hash.finalize()))
}

/// Complete reviewed staged tree, no recursion through symlinks. Include
/// relative paths, node types, file bytes/modes and symlink targets. Reject
/// escaped or dangling links and nonregular nodes instead of silently omitting
/// an input. Existing immutable package manifests may be included in the tree;
/// the operator must verify their provenance before accepting the tree pin.
fn tree_digest(root: &Path) -> Result<String, Box<dyn std::error::Error>> {
    let mut directories = vec![root.to_path_buf()];
    let mut entries = Vec::new();
    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(directory)? {
            let path = entry?.path();
            if fs::symlink_metadata(&path)?.is_dir() {
                directories.push(path.clone());
            }
            entries.push(path);
        }
    }
    entries.sort();
    let mut hash = Sha256::new();
    hash.update(b"conduit.sdk-tree@1\0");
    for path in entries {
        let relative = path
            .strip_prefix(root)?
            .to_str()
            .ok_or("non-UTF8 SDK path")?;
        let metadata = fs::symlink_metadata(&path)?;
        hash.update((relative.len() as u64).to_le_bytes());
        hash.update(relative.as_bytes());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            hash.update(metadata.permissions().mode().to_le_bytes());
        }
        if metadata.is_file() {
            hash.update(b"file\0");
            hash.update(metadata.len().to_le_bytes());
            hash.update(hash_file(&path)?.as_bytes());
        } else if metadata.is_dir() {
            hash.update(b"dir\0");
        } else if metadata.file_type().is_symlink() {
            let actual = path.canonicalize()?;
            if !actual.starts_with(root) {
                return Err("SDK symlink escapes reviewed tree".into());
            }
            let target = fs::read_link(&path)?;
            hash.update(b"link\0");
            let target = target.to_str().ok_or("non-UTF8 SDK symlink")?;
            hash.update((target.len() as u64).to_le_bytes());
            hash.update(target.as_bytes());
        } else {
            return Err("unsupported SDK node type".into());
        }
        hash.update(b"\n");
    }
    Ok(format!("sha256:{:x}", hash.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sdk_digest_binds_exact_files_and_refuses_escaped_or_missing_inputs() {
        let root = std::env::temp_dir().join(format!(
            "conduit-sdk-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("sysroot")).unwrap();
        fs::write(root.join("sysroot/lib"), b"reviewed bytes").unwrap();
        let first = tree_digest(&root).unwrap();
        assert_eq!(tree_digest(&root).unwrap(), first);
        fs::write(root.join("sysroot/lib"), b"substituted bytes").unwrap();
        assert_ne!(tree_digest(&root).unwrap(), first);
        fs::write(root.join("sysroot/lib"), b"reviewed bytes").unwrap();
        fs::write(root.join("sysroot/extra"), b"unexpected index").unwrap();
        assert_ne!(tree_digest(&root).unwrap(), first);
        fs::remove_file(root.join("sysroot/extra")).unwrap();
        assert!(Sdk::review(&root, Some(&first)).is_err()); // no staged compilers
        #[cfg(unix)]
        {
            let link = root.join("sysroot/link");
            std::os::unix::fs::symlink("lib", &link).unwrap();
            assert_ne!(tree_digest(&root).unwrap(), first);
            fs::remove_file(&link).unwrap();
            std::os::unix::fs::symlink(root.parent().unwrap(), &link).unwrap();
            assert!(tree_digest(&root).is_err());
            fs::remove_file(&link).unwrap();
            std::os::unix::fs::symlink("missing", &link).unwrap();
            assert!(tree_digest(&root).is_err());
        }
        fs::remove_dir_all(root).unwrap();
    }
}
