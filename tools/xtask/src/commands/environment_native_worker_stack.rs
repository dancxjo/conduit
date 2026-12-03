//! Exact Linux worker-stack custody; CPU/kernel IO profile, no physical source.
use std::{error::Error, io::Write, path::Path, process::Command};

pub(super) fn prove(root: &Path) -> Result<(), Box<dyn Error>> {
    if !cfg!(target_os = "linux") {
        return Err("native-worker-stack qualification requires Linux".into());
    }
    let result = Command::new("cargo")
        .current_dir(root)
        .args([
            "test",
            "--locked",
            "-p",
            "conduit-std-host",
            "--lib",
            "selected_native_source::worker::linux_thread::tests::",
            "--",
            "--test-threads=1",
        ])
        .output()?;
    std::io::stdout().write_all(&result.stdout)?;
    std::io::stderr().write_all(&result.stderr)?;
    if !result.status.success() {
        return Err(format!("native worker stack tests failed: {}", result.status).into());
    }
    let stdout = String::from_utf8_lossy(&result.stdout);
    let required = [
        "linux_owned_stack_ignores_cached_larger_pthread_mapping",
        "native_cancellation_and_provider_panic_retain_ordinary_worker_outcomes",
        "native_thread_metadata_is_prepared_before_provider_read",
        "owned_mapping_has_separate_inaccessible_guard",
        "owned_thread_unwind_and_mapping_limit_preserve_join_custody",
    ];
    if !stdout
        .lines()
        .any(|line| line.starts_with("test result: ok. 5 passed; 0 failed; 0 ignored;"))
        || required.iter().any(|name| {
            !stdout.lines().any(|line| {
                line.starts_with("test ") && line.contains(name) && line.ends_with(" ... ok")
            })
        })
    {
        return Err("native worker stack proof must execute all five owning contracts".into());
    }
    super::execute(Command::new("cargo").current_dir(root).args([
        "clippy",
        "--locked",
        "-p",
        "conduit-std-host",
        "--lib",
        "--tests",
        "--",
        "-D",
        "warnings",
    ]))
}
