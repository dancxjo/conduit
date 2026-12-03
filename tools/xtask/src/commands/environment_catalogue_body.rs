//! Actual environmental catalogue Source through the ordinary selected Body kernel.
use std::{error::Error, io::Write, path::Path, process::Command};

pub(super) fn prove(root: &Path) -> Result<(), Box<dyn Error>> {
    let result = Command::new("cargo")
        .current_dir(root)
        .args([
            "test",
            "--locked",
            "-p",
            "conduit-std-host",
            "--test",
            "environment_catalogue_body",
            "--",
            "--test-threads=1",
            "--nocapture",
        ])
        .stderr(std::process::Stdio::inherit())
        .output()?;
    std::io::stdout().write_all(&result.stdout)?;
    let output = String::from_utf8_lossy(&result.stdout);
    let parent = output
        .lines()
        .any(|line| line.starts_with("test result: ok. 4 passed; 0 failed; 1 ignored;"));
    let recovery = output.contains("reentry::fresh_process_catalogue_recovery ... ok")
        && output.contains("test result: ok. 1 passed; 0 failed; 0 ignored;")
        && output.contains(
            "fresh catalogue Body process: accepted recovered Current and immutable file readback",
        );
    if !result.status.success() || !parent || !recovery {
        return Err("environmental catalogue Body execution/recovery proof failed".into());
    }
    super::execute(Command::new("cargo").current_dir(root).args([
        "clippy",
        "--locked",
        "-p",
        "conduit-std-host",
        "--test",
        "environment_catalogue_body",
        "--",
        "-D",
        "warnings",
    ]))
}
