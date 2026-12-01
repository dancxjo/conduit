//! Per-user Windows activation of the verified installed executable.
use std::path::{Path, PathBuf};
use std::process::Command;

pub(super) fn activate(state_dir: &Path, executable: &Path) -> Result<(), String> {
    let state_dir = task_path(state_dir)?;
    let executable = task_path(executable)?;
    let task_root_digest = super::digest(state_dir.as_bytes());
    let task_root_hash = task_root_digest
        .strip_prefix("sha256:")
        .ok_or("Windows task digest has the wrong format")?;
    let system_root =
        std::env::var_os("SystemRoot").ok_or("Windows system directory unavailable")?;
    let powershell =
        PathBuf::from(system_root).join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let result = Command::new(powershell)
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
        .arg(include_str!("windows_activate.ps1"))
        .env("CONDUIT_TASK_ROOT", state_dir)
        .env("CONDUIT_TASK_BINARY", executable)
        .env("CONDUIT_TASK_ROOT_HASH", task_root_hash)
        .output()
        .map_err(|error| format!("open Windows Task Scheduler: {error}"))?;
    if !result.status.success() {
        return Err(format!(
            "Windows durable host activation failed ({}): {}",
            result.status,
            String::from_utf8_lossy(&result.stderr).trim()
        ));
    }
    Ok(())
}

fn task_path(path: &Path) -> Result<String, String> {
    let canonical = std::fs::canonicalize(path)
        .map_err(|error| format!("resolve installed Windows task path: {error}"))?;
    let canonical = canonical
        .to_str()
        .ok_or("Windows task path is not Unicode")?;
    let path = canonical.strip_prefix(r"\\?\").unwrap_or(canonical);
    let bytes = path.as_bytes();
    // Scheduler paths must be local drive paths. It can substitute environment
    // variables in action fields, so an authored percent cannot pass through.
    if !bytes.first().is_some_and(u8::is_ascii_alphabetic)
        || bytes.get(1..3) != Some(b":\\")
        || path.contains(['%', '"'])
        || path.chars().any(char::is_control)
        || path.ends_with('\\')
    {
        return Err("Windows task path is not a supported local absolute path".into());
    }
    Ok(path.to_owned())
}
