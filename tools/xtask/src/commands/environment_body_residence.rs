//! Owned State/content preparation receipts needed by the ordinary Body recorder.
use std::{error::Error, io::Write, path::Path, process::Command};

pub(super) fn layout(root: &Path) -> Result<(), Box<dyn Error>> {
    for (package, target, minimum) in [
        ("conduit-core", "sealed_state", 7),
        ("conduit-core", "state_initialization_layout", 3),
        ("conduit-core", "canonical_value_storage", 2),
        ("conduit-core", "structured_info", 1),
        ("conduit-core", "selected_fore_verification_layout", 3),
        ("conduit-plan-lowering", "owned_state_content_layout", 2),
        ("conduit-plan-lowering", "bounded_local_layout", 4),
        ("conduit-plan-lowering", "owned_fore_line_layout", 3),
    ] {
        tests(root, package, target, minimum, None)?;
    }

    super::execute(Command::new("cargo").current_dir(root).args([
        "clippy",
        "--locked",
        "-p",
        "conduit-core",
        "-p",
        "conduit-plan-lowering",
        "--lib",
        "--tests",
        "--",
        "-D",
        "warnings",
    ]))?;
    super::execute(Command::new("cargo").current_dir(root).args([
        "check",
        "--locked",
        "-p",
        "conduit-core",
        "--no-default-features",
        "--target",
        "thumbv6m-none-eabi",
    ]))
}

/// Decode/preparation qualification of the ordinary optional reference constructor.
pub(super) fn expression(root: &Path) -> Result<(), Box<dyn Error>> {
    tests(root, "conduit-plot", "prepared_expression_storage", 4, None)?;
    tests(
        root,
        "conduit-semantic-catalog",
        "prepared_expression_storage",
        1,
        Some("kernel-step"),
    )?;
    tests(
        root,
        "conduit-semantic-catalog",
        "pure_expression_contract_storage",
        3,
        Some("kernel-step"),
    )?;
    super::execute(Command::new("cargo").current_dir(root).args([
        "clippy",
        "--locked",
        "-p",
        "conduit-plot",
        "-p",
        "conduit-semantic-catalog",
        "--features",
        "conduit-semantic-catalog/kernel-step",
        "--lib",
        "--tests",
        "--",
        "-D",
        "warnings",
    ]))
}
/// Ordinary selected-IMAGE execution, including a separately invoked recovery process.
pub(super) fn runtime(root: &Path) -> Result<(), Box<dyn Error>> {
    let result = Command::new("cargo")
        .current_dir(root)
        .args([
            "test",
            "--locked",
            "-p",
            "conduit-std-host",
            "--test",
            "body_residence",
            "--",
            "--test-threads=1",
            "--nocapture",
        ])
        .stderr(std::process::Stdio::inherit())
        .output()?;
    std::io::stdout().write_all(&result.stdout)?;
    std::io::stderr().write_all(&result.stderr)?;
    let output = String::from_utf8_lossy(&result.stdout);
    let summary = output.lines().any(|line| {
        line.strip_prefix("test result: ok. ")
            .and_then(|line| line.split_once(" passed;"))
            .is_some_and(|(count, rest)| {
                count.parse::<usize>().is_ok_and(|n| n >= 11)
                    && rest.starts_with(" 0 failed; 2 ignored;")
            })
    });
    // The child writes directly to inherited stdout, so its output may appear
    // between the parent test name and verdict. Require its own exact verdict.
    let recovery = output.contains("qualification::fresh_process_recovery ... ok")
        && output.contains("test result: ok. 1 passed; 0 failed; 0 ignored;");
    let helper = output.contains(
        "qualification::fresh_process_recovery ... ignored, fresh child process invoked by",
    );
    let loss = output
        .contains("process_loss::publish_and_exit ... ignored, invoked in a disposable child")
        && output.contains("verified torn candidate and independent predecessor read")
        && output.contains("verified committed successor and stale replay refusal");
    if !result.status.success() || !summary || !recovery || !helper || !loss {
        return Err("ordinary Body residence execution/recovery proof failed".into());
    }
    for (package, filter, minimum) in [
        (
            "conduit-std-host",
            "image_initialization::body_residence::recipes::catalog_tests",
            1,
        ),
        ("conduit-host-hosted", "directory_initialization::tests", 2),
        ("conduit-linux-snapshot-store", "directory::tests", 3),
    ] {
        unit_tests(root, package, filter, minimum)?;
    }
    // The distinct recording profile must select its Back and retain the
    // committed observer; generic JSON recovery does not prove that path.
    tests(root, "conduit-std-host", "recording_image", 3, None)?;
    // Selected Text shares snapshot call identities with JSON. Preserve its
    // ordinary Body handler while the new residences dispatch only owned nodes.
    tests(root, "conduit-std-host", "text_file_play", 4, None)?;
    Ok(())
}

/// Installed Recorder publication and fresh-Boot recovery on real pinned TLS.
/// The sample acquisition and process interruption are software fixtures.
pub(super) fn installed_recording(
    root: &Path,
    conduit_bin: Option<&Path>,
) -> Result<(), Box<dyn Error>> {
    if !cfg!(target_os = "linux") {
        return Err("installed Recorder qualification requires Linux".into());
    }
    let conduit_bin = conduit_bin.map(Path::canonicalize).transpose()?;
    let sampler = build_recording_sampler(root)?;
    for case in [
        "installed_producer_publishes_and_retires_on_pinned_tls",
        "fresh_boot_after_recorder_effect_recovers_and_retires_exact_generation",
        "fresh_boot_recovers_signed_recording_that_never_reached_owner",
        "selected_owner_route_returns_acceptance_only_for_the_retained_source_commit",
        "fresh_boot_recovers_and_retires_from_archived_recorder_acceptance",
        "same_body_accepts_and_retires_two_independent_installed_recording_producers",
    ] {
        let name =
            format!("durable_host::owner::controller::tests::member_carrier::publication::{case}");
        let mut command = Command::new("cargo");
        command
            .current_dir(root)
            .args([
                "test", "--locked", "-p", "conduit", "--bin", "conduit", &name, "--", "--exact",
            ])
            .env_remove("CONDUIT_RECORDING_PROOF_BIN")
            .env("CONDUIT_RECORDING_SAMPLER_PROBE", &sampler);
        if let Some(binary) = &conduit_bin {
            command.env("CONDUIT_RECORDING_PROOF_BIN", binary);
        }
        let result = command.output()?;
        std::io::stdout().write_all(&result.stdout)?;
        std::io::stderr().write_all(&result.stderr)?;
        let output = String::from_utf8_lossy(&result.stdout);
        let summary = output
            .lines()
            .rfind(|line| line.starts_with("test result:"));
        if !result.status.success()
            || !summary.is_some_and(|line| {
                line.starts_with("test result: ok. 1 passed; 0 failed; 0 ignored;")
            })
            || !output.contains("recording_recovery_producer_process ... ok")
            || !output.contains("fresh_producer_process_recovers_exact_retired_reference ... ok")
        {
            return Err(format!("installed Recorder qualification failed: {case}").into());
        }
    }
    Ok(())
}

/// Build the standalone appliance test before running the product proof. The
/// installed test executes this exact binary with its own producer Host/Boot.
pub(super) fn build_recording_sampler(root: &Path) -> Result<std::path::PathBuf, Box<dyn Error>> {
    let output = Command::new("cargo")
        .current_dir(root)
        .args([
            "test",
            "--locked",
            "--manifest-path",
            "bodies/environment/runtime/Cargo.toml",
            "--features",
            "construction,recording",
            "--test",
            "appliance_kernel",
            "--no-run",
            "--message-format=json",
        ])
        .env("CARGO_TARGET_DIR", root.join("target"))
        .output()?;
    std::io::stderr().write_all(&output.stderr)?;
    if !output.status.success() {
        std::io::stderr().write_all(&output.stdout)?;
        return Err("authored sampler proof build failed".into());
    }
    let mut executables = String::from_utf8(output.stdout)?
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|message| {
            message["reason"] == "compiler-artifact"
                && message["target"]["name"] == "appliance_kernel"
        })
        .filter_map(|message| message["executable"].as_str().map(std::path::PathBuf::from))
        .collect::<Vec<_>>();
    if executables.len() != 1 {
        return Err("Cargo did not report exactly one authored sampler proof executable".into());
    }
    let executable = executables.pop().unwrap().canonicalize()?;
    if !executable.is_file() {
        return Err("authored sampler proof executable is missing".into());
    }
    Ok(executable)
}

fn unit_tests(
    root: &Path,
    package: &str,
    filter: &str,
    minimum: usize,
) -> Result<(), Box<dyn Error>> {
    let result = Command::new("cargo")
        .current_dir(root)
        .args([
            "test",
            "--locked",
            "-p",
            package,
            "--lib",
            filter,
            "--",
            "--test-threads=1",
        ])
        .stderr(std::process::Stdio::inherit())
        .output()?;
    std::io::stdout().write_all(&result.stdout)?;
    let qualified = String::from_utf8_lossy(&result.stdout).lines().any(|line| {
        line.strip_prefix("test result: ok. ")
            .and_then(|line| line.split_once(" passed;"))
            .is_some_and(|(count, rest)| {
                count.parse::<usize>().is_ok_and(|n| n >= minimum)
                    && rest.starts_with(" 0 failed; 0 ignored;")
            })
    });
    if !result.status.success() || !qualified {
        return Err(format!("Body residence admission proof failed: {package}/{filter}").into());
    }
    Ok(())
}

fn tests(
    root: &Path,
    package: &str,
    target: &str,
    minimum: usize,
    features: Option<&str>,
) -> Result<(), Box<dyn Error>> {
    let mut command = Command::new("cargo");
    command
        .current_dir(root)
        .args(["test", "--locked", "-p", package, "--test", target]);
    if let Some(features) = features {
        command.args(["--features", features]);
    }
    let result = command.output()?;
    std::io::stdout().write_all(&result.stdout)?;
    std::io::stderr().write_all(&result.stderr)?;
    let qualified = String::from_utf8_lossy(&result.stdout).lines().any(|line| {
        line.strip_prefix("test result: ok. ")
            .and_then(|line| line.split_once(" passed;"))
            .is_some_and(|(count, rest)| {
                count.parse::<usize>().is_ok_and(|n| n >= minimum)
                    && rest.starts_with(" 0 failed; 0 ignored;")
            })
    });
    if !result.status.success() || !qualified {
        return Err(format!("Body residence owned-layout proof failed: {package}/{target}").into());
    }
    Ok(())
}
