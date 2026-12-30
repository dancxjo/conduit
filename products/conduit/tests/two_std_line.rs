use std::{fs, path::PathBuf, process::Command};

struct Scratch(PathBuf);

impl Scratch {
    fn new(case: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("conduit-line-{case}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn run(&self, source: &str) -> Command {
        let plot = self.0.join("main.conduit");
        fs::write(&plot, source).unwrap();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_conduit"));
        cmd.arg("run")
            .arg(plot)
            .current_dir(&self.0)
            .args(["--artifacts", "artifacts"]);
        cmd
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const ORIGINAL: &str = include_str!("../../../plots/signal-demo/main.conduit");
const CHANGED: &str = r#"plot signal-demo {
    pulse: flow/pulse(count = 3, period-ms = 17, initial = true)
    show: face/show("Signal")
    pulse >> show
}."#;

fn assert_split_refusal(case: &str, source: &str, await_terminal: bool) {
    let dir = Scratch::new(case);
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../proof/fixtures");
    let mut cmd = dir.run(source);
    cmd.arg("--body")
        .arg(fixtures.join("bodies/std-line.body.conduit"))
        .arg("--placements")
        .arg(fixtures.join("placements/std-body-line.placements"))
        .args(["--report", "report.json"]);
    if await_terminal {
        cmd.arg("--await-terminal");
    }
    let output = cmd.output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success(),
        "unexpected completion: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(
        stderr.contains("unsupported remote execution")
            && stderr.contains("body-line/body:std-line/host/clock/body:std-line/host/serial"),
        "{stderr}"
    );
    assert!(output.stdout.is_empty());
    assert!(!dir.0.join("artifacts").exists());
    assert!(!dir.0.join("report.json").exists());
}

#[test]
fn transport_conformance_sequence_is_not_an_installed_play() {
    assert_split_refusal("original", ORIGINAL, false);
}

#[test]
fn changed_pulse_cannot_run_the_fixed_transport_sequence() {
    assert_split_refusal("changed", CHANGED, true);
}

#[test]
fn installed_local_signal_demo_presents_all_sixteen_values_and_completes() {
    assert_local_signals("canonical", ORIGINAL, 16, false);
}

#[test]
fn local_changed_pulse_preserves_order_and_completed_sign() {
    assert_local_signals("local", CHANGED, 3, true);
}

fn assert_local_signals(case: &str, source: &str, count: usize, first: bool) {
    let dir = Scratch::new(case);
    let output = dir.run(source).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let expected = |i: usize| first ^ (i % 2 == 1);
    let lines: Vec<_> = stdout
        .lines()
        .filter(|s| s.starts_with("signal "))
        .collect();
    assert_eq!(lines.len(), count);
    for (i, line) in lines.iter().enumerate() {
        let state = if expected(i) { "on" } else { "off" };
        assert_eq!(*line, format!("signal {i} {state}"));
    }

    let mut play = None;
    let mut signs = Vec::new();
    for entry in fs::read_dir(dir.0.join("artifacts")).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("sign-") {
            // Exercise the public envelope and identity validator on every Sign.
            let checked = Command::new(env!("CARGO_BIN_EXE_conduit"))
                .arg("inspect")
                .arg(entry.path())
                .current_dir(&dir.0)
                .output()
                .unwrap();
            assert!(
                checked.status.success(),
                "{}",
                String::from_utf8_lossy(&checked.stderr)
            );
            let doc: serde_json::Value =
                serde_json::from_slice(&fs::read(entry.path()).unwrap()).unwrap();
            signs.push((doc["identity"]["sequence"].as_u64().unwrap(), doc));
        } else if name.starts_with("play-") {
            assert!(play.is_none());
            play = Some(
                serde_json::from_slice::<serde_json::Value>(&fs::read(entry.path()).unwrap())
                    .unwrap(),
            );
        }
    }
    let play = play.expect("one retained local Play");
    assert_eq!(
        play["plan"]["source_document_id"],
        conduit_plot::canonical_source_document_id(source).as_str()
    );
    assert_eq!(play["plan"]["fragments"].as_array().unwrap().len(), 1);
    assert_eq!(play["play"]["terminal_disposition"], "Completed");
    signs.sort_by_key(|(seq, _)| *seq);
    assert_eq!(signs.len(), count + 1);
    for (i, (sequence, doc)) in signs.iter().enumerate() {
        assert_eq!(*sequence, i as u64);
        assert_eq!(doc["play"], play);
        let kind = &doc["sign"]["kind"];
        if i == count {
            assert_eq!(kind["PlanTerminal"]["disposition"], "Completed");
        } else {
            let presented = &kind["ValuePresented"];
            assert_eq!(presented["label"], "Signal");
            let value = &presented["value"];
            assert_eq!(value["value_kind"], "value/signal");
            let mut bytes = sequence.to_le_bytes().to_vec();
            bytes.push(u8::from(expected(i)));
            assert_eq!(value["encoded"], serde_json::json!(bytes));
        }
    }
}
