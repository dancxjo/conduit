//! Actual public CLI/Owner effects need the supported release-sized executable.
use std::{error::Error, io::Write, path::Path, process::Command};
pub(super) fn prove(root: &Path) -> Result<(), Box<dyn Error>> {
    let result = Command::new("cargo")
        .current_dir(root)
        .args([
            "test",
            "--locked",
            "--release",
            "-p",
            "conduit",
            "--test",
            "selected_body_residence",
            "--",
            "--ignored",
            "--test-threads=1",
            "--nocapture",
        ])
        .stderr(std::process::Stdio::inherit())
        .output()?;
    std::io::stdout().write_all(&result.stdout)?;
    let output = String::from_utf8_lossy(&result.stdout);
    if !result.status.success()
        || !output
            .lines()
            .any(|line| line.starts_with("test result: ok. 3 passed; 0 failed; 0 ignored;"))
    {
        return Err("public selected Body residence qualification failed".into());
    }
    Ok(())
}
