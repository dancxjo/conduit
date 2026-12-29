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
fn local_changed_pulse_preserves_order_and_completed_sign() {
    let dir = Scratch::new("local");
    let output = dir.run(CHANGED).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        stdout
            .lines()
            .filter(|s| s.starts_with("signal "))
            .collect::<Vec<_>>(),
        ["signal 0 on", "signal 1 off", "signal 2 on"]
    );
    let mut signs = Vec::new();
    for entry in fs::read_dir(dir.0.join("artifacts")).unwrap() {
        let entry = entry.unwrap();
        if entry.file_name().to_string_lossy().starts_with("sign-") {
            let doc: serde_json::Value =
                serde_json::from_slice(&fs::read(entry.path()).unwrap()).unwrap();
            signs.push((doc["identity"]["sequence"].as_u64().unwrap(), doc));
        }
    }
    signs.sort_by_key(|(seq, _)| *seq);
    assert_eq!(signs.len(), 4);
    for (i, (sequence, doc)) in signs.iter().enumerate() {
        assert_eq!(*sequence, i as u64);
        assert_eq!(doc["play"]["identity"], signs[0].1["play"]["identity"]);
        let kind = &doc["sign"]["kind"];
        if i == 3 {
            assert_eq!(kind["PlanTerminal"]["disposition"], "Completed");
        } else {
            let value = &kind["ValuePresented"]["value"];
            assert_eq!(value["value_kind"], "value/signal");
            let mut bytes = sequence.to_le_bytes().to_vec();
            bytes.push(u8::from(i != 1));
            assert_eq!(value["encoded"], serde_json::json!(bytes));
        }
    }
}
