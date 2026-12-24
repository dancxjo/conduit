//! Ordinary installed CLI, stdin Fore and fresh-process offline inspection.
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn run(input: &str, name: &str, success: bool) -> std::path::PathBuf {
    let plot =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plots/quantity-projection/main.conduit");
    run_plot(input, name, success, &plot)
}

fn run_plot(input: &str, name: &str, success: bool, plot: &Path) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("numerical-inputs-{}-{name}", std::process::id()));
    let mut child = Command::new(env!("CARGO_BIN_EXE_conduit"))
        .arg("run")
        .arg(plot)
        .arg("--artifacts")
        .arg(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(
        output.status.success(),
        success,
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fs::read(dir.join("source.conduit")).unwrap(),
        fs::read(plot).unwrap()
    );
    dir
}
fn inspect(path: &Path, success: bool) -> String {
    let result = Command::new(env!("CARGO_BIN_EXE_conduit"))
        .arg("inspect")
        .arg(path)
        .output()
        .unwrap();
    assert_eq!(
        result.status.success(),
        success,
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    if !success {
        assert!(result.stdout.is_empty());
    }
    String::from_utf8(result.stdout).unwrap()
}
fn verify(dir: &Path, file: &str, index: u16, success: bool) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_conduit"))
        .arg("inspect")
        .arg(dir.join(file))
        .arg("--inputs")
        .arg(dir.join("inputs.json"))
        .arg("--invocation")
        .arg(index.to_string())
        .output()
        .unwrap();
    assert_eq!(
        out.status.success(),
        success,
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    if !success {
        assert!(out.stdout.is_empty());
    }
    String::from_utf8(out.stdout).unwrap()
}
#[test]
fn accepted_pairs_are_ordered_and_rechecked_against_their_child_play() {
    let dir = run("0.3m\n1.5m\n", "two", true);
    let frame = "projection-0.cpe";
    assert!(inspect(&dir.join(frame), true).contains("remain unverified"));
    let replay = verify(&dir, frame, 0, true);
    assert!(replay.contains("Verified Near reconstruction"));
    let cost = conduit_std_host::numerical_fore::NumericalReplayWork::required(2, 1);
    assert!(replay.contains(&format!("reserved limb work {cost}")));
    for limit in [0, cost - 1, cost, u64::MAX] {
        let result = Command::new(env!("CARGO_BIN_EXE_conduit"))
            .arg("inspect")
            .arg(dir.join(frame))
            .arg("--inputs")
            .arg(dir.join("inputs.json"))
            .args(["--invocation", "0", "--replay-work"])
            .arg(limit.to_string())
            .output()
            .unwrap();
        if limit < cost {
            assert!(!result.status.success());
            assert!(result.stdout.is_empty());
            assert!(String::from_utf8_lossy(&result.stderr)
                .contains(&format!("requires {cost} limb work units")));
        } else {
            assert!(result.status.success());
            assert_eq!(result.stdout, replay.as_bytes());
        }
    }
    assert!(replay.contains("numeric/near-fore-reconstruction@1"));
    // The first value requires rounding. The second is exactly representable.
    // A consumer can tighten its own tolerance without changing the producer report.
    for (index, limit, accepted) in [
        (0, "0.001m", true),
        (0, "1m", true),
        (0, "0m", false),
        (1, "0m", true),
        (1, "1s", false),
        (1, "invalid", false),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_conduit"))
            .arg("inspect")
            .arg(dir.join(format!("projection-{index}.cpe")))
            .arg("--inputs")
            .arg(dir.join("inputs.json"))
            .arg("--invocation")
            .arg(index.to_string())
            .args(["--consumer-limit", limit])
            .output()
            .unwrap();
        assert_eq!(
            out.status.success(),
            accepted,
            "{index} {limit} {}",
            String::from_utf8_lossy(&out.stderr)
        );
        if !accepted {
            assert!(out.stdout.is_empty());
        } else if index == 0 {
            assert_eq!(out.stdout, replay.as_bytes());
        }
    }
    verify(&dir, frame, 1, false);
    verify(&dir, frame, 2, false);
    let bytes = fs::read(dir.join(frame)).unwrap();
    for mut bad in [bytes.clone(), bytes[..bytes.len() - 1].to_vec(), Vec::new()] {
        if bad.len() == bytes.len() {
            bad[10] ^= 1;
        }
        fs::write(dir.join("bad.cpe"), bad).unwrap();
        verify(&dir, "bad.cpe", 0, false);
    }
    let file = dir.join("inputs.json");
    let text = inspect(&file, true);
    assert!(text.contains("accepted pairs 2"));
    assert!(text.contains("invocation 1 child"));
    let original: serde_json::Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    for mutation in 0..8 {
        let mut altered = original.clone();
        match mutation {
            0 => altered["pairs"][0]["output"] = original["pairs"][1]["output"].clone(),
            1 => altered["pairs"][0]["input"] = original["pairs"][1]["input"].clone(),
            2 => altered["pairs"][0]["child"] = original["pairs"][1]["child"].clone(),
            3 => altered["pairs"].as_array_mut().unwrap().reverse(),
            4 => altered["body"]["plots"][0]["plan"]["source_document_id"] = "foreign".into(),
            5 => altered["accepted"] = 1.into(),
            6 => {
                for key in ["input", "output"] {
                    altered["pairs"][0][key] = original["pairs"][1][key].clone();
                }
            }
            _ => altered["play"]["play_sequence"] = 999.into(),
        }
        let path = dir.join("altered.json");
        fs::write(&path, serde_json::to_vec(&altered).unwrap()).unwrap();
        inspect(&path, false);
    }
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn empty_and_refused_inputs_never_invent_accepted_pairs() {
    for (input, name, success, count) in [
        ("", "empty", true, 0),
        ("3m\nmalformed\n", "prefix", false, 1),
    ] {
        let dir = run(input, name, success);
        let text = inspect(&dir.join("inputs.json"), true);
        assert!(text.contains(&format!("accepted pairs {count}")));
        assert!(!dir.join(format!("projection-{count}.cpe")).exists());
        fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn exhausted_play_retains_all_sixty_four_pairs_without_starting_a_successor() {
    let dir = run(&"3m\n".repeat(65), "limit", false);
    let text = inspect(&dir.join("inputs.json"), true);
    assert!(text.contains("accepted pairs 64"));
    assert_eq!(
        text.lines()
            .filter(|line| line.starts_with("invocation "))
            .count(),
        64
    );
    assert!(text.contains("invocation 63 child"));
    assert!(dir.join("projection-63.cpe").is_file());
    assert!(!dir.join("projection-64.cpe").exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn inspector_rejects_an_exact_result_from_another_producer_allowance() {
    let dir = run("1.5m\n", "policy", true);
    let other = dir.join("other.conduit");
    let source = fs::read_to_string(dir.join("source.conduit")).unwrap();
    assert!(source.contains("limit = 0.01m"));
    fs::write(&other, source.replace("limit = 0.01m", "limit = 0.02m")).unwrap();
    let foreign = run_plot("1.5m\n", "other-policy", true, &other);
    let read = |dir: &Path| -> serde_json::Value {
        serde_json::from_slice(&fs::read(dir.join("inputs.json")).unwrap()).unwrap()
    };
    let mut inventory = read(&dir);
    let alternate = read(&foreign);
    let output = &alternate["pairs"][0]["output"];
    assert_ne!(inventory["pairs"][0]["output"], *output);
    inventory["pairs"][0]["output"] = output.clone();
    let path = dir.join("substituted.json");
    fs::write(&path, serde_json::to_vec(&inventory).unwrap()).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_conduit"))
        .arg("inspect")
        .arg(path)
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    // Require the policy check itself to refuse before the inventory digest.
    let error = String::from_utf8_lossy(&result.stderr);
    assert!(
        error.contains("differs from sealed producer policy"),
        "{error}"
    );
    fs::remove_dir_all(foreign).unwrap();
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn enclosed_each_commits_and_replays_two_symbolic_inputs() {
    let plot = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../plots/quantity-projection/enclosed.conduit");
    let dir = run_plot("pi rad\n0 rad\n", "enclosed", true, &plot);
    assert!(inspect(&dir.join("inputs.json"), true).contains("accepted pairs 2"));
    for index in 0..2 {
        let name = format!("projection-{index}.cpe");
        assert!(verify(&dir, &name, index, true)
            .contains("numeric/enclosed-quantity-binary32-evidence@1"));
        verify(&dir, &name, 1 - index, false);
    }
    // The consumer's own policy can tighten the bound, never replace it.
    let required = conduit_std_host::numerical_fore::NumericalReplayWork::required(2, 1);
    for (index, limit, budget, accepted) in [
        (0, "0.0000001rad", required, true),
        (0, "0rad", required, false),
        (1, "0rad", required, true),
        (1, "0m", required, false),
        (1, "0rad", required - 1, false),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_conduit"))
            .arg("inspect")
            .arg(dir.join(format!("projection-{index}.cpe")))
            .arg("--inputs")
            .arg(dir.join("inputs.json"))
            .arg("--invocation")
            .arg(index.to_string())
            .arg("--consumer-limit")
            .arg(limit)
            .arg("--replay-work")
            .arg(budget.to_string())
            .output()
            .unwrap();
        assert_eq!(
            output.status.success(),
            accepted,
            "{index} {limit} {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stdout.is_empty(), !accepted);
    }
    fs::remove_dir_all(dir).unwrap();
}
