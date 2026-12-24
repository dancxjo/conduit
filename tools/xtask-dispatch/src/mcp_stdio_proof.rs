//! Explicit actual-process MCP stdio checkpoint. No installed user state,
//! remote service, or additional automatic CI job is selected by this command.
use crate::workspace::workspace_root;
use serde_json::Value;
use std::{
    path::PathBuf,
    process::{Command, Stdio},
};

pub(super) fn run(arguments: &[String]) -> Result<(), String> {
    if arguments == ["--help"] || arguments == ["-h"] {
        println!("cargo xtask prove mcp-stdio\nBuild the exact local hosted Conduit executable and exercise disposable owner MCP stdio.");
        return Ok(());
    }
    if !arguments.is_empty() {
        return Err("usage: cargo xtask prove mcp-stdio".into());
    }
    if !cfg!(unix) {
        return Err("MCP stdio proof requires local Unix hosted owner".into());
    }
    let root = workspace_root()?;
    let build = Command::new("cargo")
        .args([
            "build",
            "--locked",
            "-p",
            "conduit",
            "--bin",
            "conduit",
            "--message-format=json-render-diagnostics",
        ])
        .current_dir(&root)
        .stderr(Stdio::inherit())
        .output()
        .map_err(|error| format!("build installed MCP stdio binary: {error}"))?;
    if !build.status.success() {
        return Err("MCP stdio product build failed".into());
    }
    // Cargo's actual compiler-artifact receipt names the executable. Never
    // guess from a target path or use a previously installed user's binary.
    let mut executables = Vec::new();
    for line in String::from_utf8(build.stdout)
        .map_err(|_| "Cargo receipt is not UTF-8")?
        .lines()
    {
        let value: Value =
            serde_json::from_str(line).map_err(|_| "Cargo compiler receipt is invalid")?;
        if value["reason"] == "compiler-artifact"
            && value["target"]["name"] == "conduit"
            && value["target"]["kind"]
                .as_array()
                .is_some_and(|kinds| kinds.iter().any(|kind| kind == "bin"))
        {
            if let Some(executable) = value["executable"].as_str() {
                executables.push(PathBuf::from(executable));
            }
        }
    }
    let [executable] = executables.as_slice() else {
        return Err("MCP stdio build did not identify exactly one product executable".into());
    };
    if !executable.is_file() {
        return Err("MCP stdio product executable is missing".into());
    }
    for name in [
        "actual_stdio_child_serves_one_selected_resource_and_retires_on_exit",
        "actual_stdio_stalled_output_and_raw_pipelining_release_service",
        "actual_stdio_action_waits_for_explicit_owner_terminal_selection",
    ] {
        let test = format!("durable_host_control::mcp_attach::tests::{name}");
        let proof = Command::new("cargo")
            .args([
                "test",
                "--locked",
                "-p",
                "conduit",
                "--bin",
                "conduit",
                &test,
                "--",
                "--ignored",
                "--exact",
                "--test-threads=1",
            ])
            .env("CONDUIT_MCP_STDIO_TEST_BIN", executable)
            .current_dir(&root)
            .stderr(Stdio::inherit())
            .output()
            .map_err(|error| format!("run actual MCP stdio child proof: {error}"))?;
        let receipt =
            String::from_utf8(proof.stdout).map_err(|_| "MCP proof output is not UTF-8")?;
        print!("{receipt}");
        if !proof.status.success() {
            return Err(format!("actual MCP stdio child proof failed: {test}"));
        }
        if !receipt
            .lines()
            .any(|line| line == format!("test {test} ... ok"))
            || !receipt
                .lines()
                .any(|line| line.starts_with("test result: ok. 1 passed; 0 failed; 0 ignored;"))
        {
            return Err(format!(
                "actual MCP stdio child proof did not execute exactly one test: {test}"
            ));
        }
    }
    Ok(())
}
