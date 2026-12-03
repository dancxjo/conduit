//! Actual public CLI/Owner effects need the supported release-sized executable.
use std::{error::Error, io::Write, path::Path, process::Command};
pub(super) fn prove(root: &Path) -> Result<(), Box<dyn Error>> {
    let required = [
        "public_configuration_rejects_foreign_reference_and_owner_rejects_wrong_source_before_effect",
        "public_readonly_neutral_body_recovers_none_without_json_fore_and_refuses_payload",
        "public_selected_owner_commits_exact_reference_and_occupied_retry_preserves_state",
        "public_stopped_readonly_transition_recovers_same_body_reference_on_new_boot",
        "refused_stopped_transition_preserves_complete_old_tuple_and_remains_executable",
        "interrupted_transition_journal_replays_selection_sources_and_same_body_together",
    ];
    tests(
        root,
        &[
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
        ],
        "test result: ok. 6 passed; 0 failed; 0 ignored;",
        &required,
    )?;
    tests(
        root,
        &[
            "test",
            "--locked",
            "-p",
            "conduit",
            "--bin",
            "conduit",
            "installation_binding_growth_refuses_before_journal_and_preserves_readable_tuple",
            "--",
            "--test-threads=1",
        ],
        "test result: ok. 1 passed; 0 failed; 0 ignored;",
        &["installation_binding_growth_refuses_before_journal_and_preserves_readable_tuple"],
    )
}
fn tests(
    root: &Path,
    arguments: &[&str],
    summary: &str,
    required: &[&str],
) -> Result<(), Box<dyn Error>> {
    let result = Command::new("cargo")
        .current_dir(root)
        .args(arguments)
        .stderr(std::process::Stdio::inherit())
        .output()?;
    std::io::stdout().write_all(&result.stdout)?;
    let output = String::from_utf8_lossy(&result.stdout);
    if !result.status.success()
        || !output.lines().any(|line| line.starts_with(summary))
        || required.iter().any(|name| {
            !output.lines().any(|line| {
                line.starts_with("test ") && line.contains(name) && line.ends_with(" ... ok")
            })
        })
    {
        return Err("public selected Body residence qualification failed".into());
    }
    Ok(())
}
