//! Authored finite sampling and retained software owners; no physical Body claim.
use std::{error::Error, path::Path, process::Command};
pub(super) fn prove(root: &Path) -> Result<(), Box<dyn Error>> {
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| root.join("target"));
    for operation in ["test", "clippy"] {
        for proof in [
            &["conduit-plot", "--test", "checked_workset"][..],
            &["conduit-plot", "--test", "expression_program_compare"],
            &[
                "conduit-semantic-catalog",
                "--features",
                "kernel-step",
                "--test",
                "ready_operation_selection",
            ],
            &[
                "conduit-semantic-catalog",
                "--features",
                "kernel-step",
                "--test",
                "portable_operation",
            ],
        ] {
            let mut shared = Command::new("cargo");
            shared
                .current_dir(root)
                .env("CARGO_TARGET_DIR", &target)
                .args([operation, "--locked", "--package"])
                .args(proof);
            if operation == "clippy" {
                shared.args(["--", "-D", "warnings"]);
            }
            super::execute(&mut shared)?;
        }
        let mut command = Command::new("cargo");
        command
            .current_dir(root)
            .env("CARGO_TARGET_DIR", &target)
            .args([
                operation,
                "--locked",
                "--manifest-path",
                "bodies/environment/runtime/Cargo.toml",
                "--features",
                "construction",
                "--lib",
                "--test",
                "construction",
                "--test",
                "sampling_value_extents",
                "--test",
                "appliance_kernel",
            ]);
        if operation == "clippy" {
            command.args(["--", "-D", "warnings"]);
        }
        super::execute(&mut command)?;
    }
    super::execute(
        Command::new("cargo")
            .current_dir(root)
            .env("CARGO_TARGET_DIR", target)
            .args([
                "check",
                "--locked",
                "--manifest-path",
                "bodies/environment/runtime/Cargo.toml",
                "--no-default-features",
                "--features",
                "appliance",
                "--lib",
            ]),
    )
}

/// Optional 32-bit Linux allocator qualification; never a physical-device claim.
pub(super) fn memory(root: &Path) -> Result<(), Box<dyn Error>> {
    if !cfg!(all(
        target_os = "linux",
        any(target_arch = "x86", target_arch = "x86_64")
    )) {
        return Err(
            "appliance-memory requires an x86 Linux host capable of running i686 Linux executables"
                .into(),
        );
    }
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| root.join("target"));
    super::execute(
        Command::new("cargo")
            .current_dir(root)
            .env("CARGO_TARGET_DIR", target)
            .env("CARGO_TARGET_I686_UNKNOWN_LINUX_MUSL_LINKER", "rust-lld")
            .args([
                "test",
                "--locked",
                "--manifest-path",
                "bodies/environment/runtime/Cargo.toml",
                "--features",
                "construction",
                "--target",
                "i686-unknown-linux-musl",
                "--test",
                "appliance_kernel",
                "--",
                "--nocapture",
                "--test-threads=1",
            ]),
    )
}
