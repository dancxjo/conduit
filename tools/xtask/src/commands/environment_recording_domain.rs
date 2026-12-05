//! DHT recording codec and publication through the existing snapshot Back.
use std::{error::Error, path::Path, process::Command};

pub(super) fn prove(root: &Path) -> Result<(), Box<dyn Error>> {
    for operation in ["test", "clippy"] {
        let mut command = Command::new("cargo");
        command.current_dir(root).args([
            operation,
            "--locked",
            "-p",
            "conduit-dht11-observation",
            "--features",
            "recording-publication",
            "--all-targets",
        ]);
        if operation == "clippy" {
            command.args(["--", "-D", "warnings"]);
        }
        super::execute(&mut command)?;
    }
    for target in ["thumbv6m-none-eabi", "wasm32-unknown-unknown"] {
        super::execute(Command::new("cargo").current_dir(root).args([
            "check",
            "--locked",
            "-p",
            "conduit-dht11-observation",
            "--no-default-features",
            "--features",
            "recording-publication",
            "--lib",
            "--target",
            target,
        ]))?;
    }
    super::execute(
        Command::new("cargo")
            .current_dir(root)
            .args([
                "test",
                "--locked",
                "--manifest-path",
                "bodies/environment/runtime/Cargo.toml",
                "--features",
                "construction,recording",
                "--test",
                "observation_kernel",
                "--test",
                "appliance_kernel",
            ])
            .env("CARGO_TARGET_DIR", root.join("target")),
    )?;
    // Publication remains opt-in; ordinary device preparation needs no snapshot Back.
    super::execute(Command::new("cargo").current_dir(root).args([
        "check",
        "--locked",
        "-p",
        "conduit-dht11-observation",
        "--no-default-features",
        "--lib",
    ]))
}
