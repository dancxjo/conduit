//! Source-to-quantity conversion, without hardware or installed Body claims.
use std::{error::Error, path::Path, process::Command};
pub(super) fn prove(root: &Path) -> Result<(), Box<dyn Error>> {
    for manifest in [
        "mechanisms/devices/dht11/Cargo.toml",
        "bodies/environment/runtime/Cargo.toml",
    ] {
        for capture in [false, true] {
            for operation in ["test", "clippy"] {
                let mut command = Command::new("cargo");
                command.current_dir(root).args([
                    operation,
                    "--locked",
                    "--manifest-path",
                    manifest,
                    "--test",
                    "source_frames",
                ]);
                if capture {
                    command.args(["--features", "source-capture"]);
                }
                if operation == "clippy" {
                    command.args(["--", "-D", "warnings"]);
                }
                if let Some(target) = std::env::var_os("CARGO_TARGET_DIR") {
                    command.env("CARGO_TARGET_DIR", target);
                } else {
                    command.env("CARGO_TARGET_DIR", root.join("target"));
                }
                if !command.status()?.success() {
                    return Err("environment Source proof failed".into());
                }
            }
        }
    }
    for (package, feature) in [
        ("conduit-embedded-build", "offer-images"),
        ("conduit-host-esp32-make", "source-definitions"),
    ] {
        for operation in ["test", "clippy", "check"] {
            let mut command = Command::new("cargo");
            command
                .current_dir(root)
                .args([operation, "--locked", "-p", package]);
            if operation == "check" {
                command.arg("--no-default-features");
            } else {
                command.args(["--features", feature]);
            }
            if operation == "clippy" {
                command.args(["--all-targets", "--", "-D", "warnings"]);
            }
            if !command.status()?.success() {
                return Err("selected software Source preparation proof failed".into());
            }
        }
    }
    Ok(())
}
