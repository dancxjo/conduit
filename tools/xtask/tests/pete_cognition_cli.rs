//! Operator trigger admission is finite and checked before provider acquisition.
use std::process::Command;
#[path = "experience_episode_loop/live_model.rs"]
mod live_model;

#[test]
fn committed_speech_is_checked_before_model_or_serial_acquisition() {
    let path = std::env::temp_dir().join(format!(
        "conduit-committed-speech-{}.json",
        std::process::id(),
    ));
    let message = conduit_tongues::CommittedUserMessage {
        turn_identity: "tongues/fixture/turn".into(),
        role: "user".into(),
        source: "committed-external-speech".into(),
        text: "What was the switch label?".into(),
    };
    let encode = conduit_tongues::encode_committed_user_message(&message).unwrap();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_xtask"))
            .args([
                "--dry-run",
                "prove",
                "pete",
                "std-cognition",
                "--serial-path",
                "/conduit/no-such-device",
                "--committed-message",
            ])
            .arg(&path)
            .output()
            .unwrap()
    };
    std::fs::write(&path, encode).unwrap();
    let accepted = run();
    std::fs::write(&path, b"{}").unwrap();
    let rejected = run();
    std::fs::remove_file(path).unwrap();
    assert!(
        accepted.status.success(),
        "{}",
        String::from_utf8_lossy(&accepted.stderr)
    );
    assert!(String::from_utf8_lossy(&accepted.stdout).contains("submit 1 utterances"));
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("invalid committed message"));
}
#[cfg(unix)]
#[path = "pete_cognition_cli/model_inventory.rs"]
mod model_inventory;

#[test]
fn invalid_model_selection_refuses_before_serial_in_both_operator_modes() {
    for cadenced in [false, true] {
        for (arguments, error) in [
            (vec!["--model-memory-mib", "0"], "--model-memory-mib"),
            (vec!["--model", " "], "--model must name"),
            (
                vec!["--model-endpoint", "http://remote:11434"],
                "--model-endpoint",
            ),
            (vec!["--model-endpoint", "http://[::1]"], "--model-endpoint"),
            (
                vec!["--model-endpoint", "http://localhost:11434/api"],
                "--model-endpoint",
            ),
            (
                vec!["--expected-model-digest", "mutable-tag"],
                "--expected-model-digest",
            ),
        ] {
            let mut command = Command::new(env!("CARGO_BIN_EXE_xtask"));
            command.args([
                "prove",
                "pete",
                "std-cognition",
                "--serial-path",
                "/conduit/no-such-device",
                "--utterance",
                "What is my battery state?",
            ]);
            if cadenced {
                command.args(["--reflection-after", "1"]);
            }
            let output = command.args(arguments).output().unwrap();
            assert!(!output.status.success());
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains(error), "{stderr}");
            assert!(!stderr.contains("open Create serial device"), "{stderr}");
        }
    }
}

#[test]
fn dry_run_preserves_explicit_model_configuration_without_acquisition() {
    for cadenced in [false, true] {
        let digest = "a".repeat(64);
        let mut command = Command::new(env!("CARGO_BIN_EXE_xtask"));
        command.args([
            "--dry-run",
            "prove",
            "pete",
            "std-cognition",
            "--model",
            "selected:fixture",
            "--model-endpoint",
            "http://[::1]:1234",
            "--model-memory-mib",
            "12288",
            "--expected-model-digest",
            &digest,
            "--serial-path",
            "/conduit/no-such-device",
            "--utterance",
            "What is my battery state?",
        ]);
        if cadenced {
            command.args(["--reflection-after", "1"]);
        }
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        for expected in [
            "selected:fixture",
            "http://[::1]:1234",
            "12288 MiB",
            &digest,
        ] {
            assert!(stdout.contains(expected), "{stdout}");
        }
        assert!(!String::from_utf8_lossy(&output.stderr).contains("CONDUIT_PETE_MODEL_EVIDENCE"));
    }
}

#[test]
fn cadenced_operator_admits_only_ordered_complete_trigger_positions() {
    for (positions, accepted) in [
        (vec![1, 3], true),
        (vec![0, 3], false),
        (vec![3, 1], false),
        (vec![1, 1, 3], false),
        (vec![1, 2], false),
        (vec![1, 4], false),
    ] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_xtask"));
        command.args([
            "--dry-run",
            "prove",
            "pete",
            "std-cognition",
            "--utterance",
            "first",
            "--utterance",
            "second",
            "--utterance",
            "third",
        ]);
        for position in positions {
            command.args(["--reflection-after", &position.to_string()]);
        }
        let output = command.output().unwrap();
        assert_eq!(
            output.status.success(),
            accepted,
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        if accepted {
            assert!(String::from_utf8_lossy(&output.stdout)
                .contains("3 utterances and 2 reflection triggers"));
        } else {
            assert!(String::from_utf8_lossy(&output.stderr).contains("reflection positions"));
        }
    }
}

#[test]
#[ignore = "requires the selected installed loopback Ollama model"]
fn live_cadenced_operator_recalls_across_a_replacement_host() {
    let selected = live_model::selection();
    let memory_mib = selected.memory_mib.to_string();
    let command = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_xtask"));
        command.args([
            "prove",
            "pete",
            "std-cognition",
            "--model",
            &selected.model,
            "--model-memory-mib",
            &memory_mib,
        ]);
        command
    };
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let evidence_root = std::env::var_os("CONDUIT_EVIDENCE_ROOT").map(std::path::PathBuf::from);
    let root = evidence_root
        .clone()
        .unwrap_or_else(std::env::temp_dir)
        .join(format!(
            "conduit-live-cadenced-cli-{}-{nonce}",
            std::process::id()
        ));
    std::fs::create_dir(&root).unwrap();
    struct Cleanup(std::path::PathBuf, bool);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            if !self.1 {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }
    let root = Cleanup(root, evidence_root.is_some());
    let read_json = |path: &std::path::Path| {
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(path).unwrap()).unwrap()
    };
    let checkpoint = root.0.join("memory");
    let first_archive = root.0.join("first.jsonl");
    let first_replay = root.0.join("first-replay.json");
    let first_receipt = root.0.join("first-model.json");
    let mut first_command = command();
    if let Some(digest) = selected.expected_digest.as_deref() {
        first_command.args(["--expected-model-digest", digest]);
    }
    let first = first_command
        .args(["--retain", "--checkpoint-dir"])
        .arg(&checkpoint)
        .arg("--model-receipt-out")
        .arg(&first_receipt)
        .arg("--episodes-out")
        .arg(&first_archive)
        .arg("--replay-out")
        .arg(&first_replay)
        .args([
            "--utterance",
            "The hallway switch label is COPPER KITE.",
            "--utterance",
            "I passed the hallway.",
            "--utterance",
            "What was the hallway switch label? Reply with the label only.",
            "--reflection-after",
            "1",
            "--reflection-after",
            "3",
        ])
        .output()
        .unwrap();
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let first_model = read_json(&first_receipt);
    let digest = first_model["discovery"]["model_content_identity"]
        .as_str()
        .expect("resolved digest for the first Ollama run");
    let rows = |path: &std::path::Path| {
        std::fs::read_to_string(path)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .collect::<Vec<_>>()
    };
    let first_rows = rows(&first_archive);
    assert_eq!(first_rows.len(), 2);
    assert_eq!(first_rows[1]["recalled_episodes"], serde_json::json!([1]));
    assert!(first_rows[1]["outcome"]["content"]
        .as_str()
        .unwrap()
        .contains("COPPER KITE"));
    let second_archive = root.0.join("second.jsonl");
    let second_replay = root.0.join("second-replay.json");
    let second_receipt = root.0.join("second-model.json");
    let second = command()
        .arg("--checkpoint-dir")
        .arg(&checkpoint)
        .args(["--expected-model-digest", digest])
        .arg("--model-receipt-out")
        .arg(&second_receipt)
        .arg("--episodes-out")
        .arg(&second_archive)
        .arg("--replay-out")
        .arg(&second_replay)
        .args([
            "--utterance",
            "What was the hallway switch label? Reply with the label only.",
            "--reflection-after",
            "1",
        ])
        .output()
        .unwrap();
    assert!(
        second.status.success(),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    let second_rows = rows(&second_archive);
    assert_eq!(
        read_json(&second_receipt)["discovery"],
        first_model["discovery"]
    );
    let resumed = &second_rows[0];
    assert_eq!(resumed["episode"], 3);
    assert_eq!(resumed["body_id"], first_rows[0]["body_id"]);
    assert_eq!(resumed["wake_id"], first_rows[0]["wake_id"]);
    assert_ne!(
        resumed["observation"]["identity"],
        first_rows[0]["observation"]["identity"]
    );
    assert_ne!(resumed["outcome"]["run"], first_rows[0]["outcome"]["run"]);
    assert!(resumed["recalled_episodes"]
        .as_array()
        .unwrap()
        .contains(&serde_json::json!(1)));
    assert!(resumed["outcome"]["content"]
        .as_str()
        .unwrap()
        .contains("COPPER KITE"));
    let first_view = read_json(&first_replay);
    let second_view = read_json(&second_replay);
    assert_ne!(
        first_view["face"]["basis"]["plan_id"],
        second_view["face"]["basis"]["plan_id"]
    );
    assert_ne!(
        first_view["face"]["basis"]["active_play_id"],
        second_view["face"]["basis"]["active_play_id"]
    );
    assert_eq!(
        first_view["timeline"]["trace"]["missing_parent_sequences"],
        serde_json::json!([])
    );
    println!("Live cadenced operator: episodes 1, 2, 3; one Body/Wake; distinct Plans, Plays, source Signs and model runs; historical label recalled.");

    let control_archive = root.0.join("empty-history.jsonl");
    let control_receipt = root.0.join("empty-history-model.json");
    let control = command()
        .arg("--checkpoint-dir")
        .arg(root.0.join("empty-memory"))
        .args(["--expected-model-digest", digest])
        .arg("--model-receipt-out")
        .arg(&control_receipt)
        .arg("--episodes-out")
        .arg(&control_archive)
        .args([
            "--utterance",
            "What was the hallway switch label? Reply with the label only.",
            "--reflection-after",
            "1",
        ])
        .output()
        .unwrap();
    assert!(
        control.status.success(),
        "{}",
        String::from_utf8_lossy(&control.stderr)
    );
    let control_rows = rows(&control_archive);
    assert_eq!(
        read_json(&control_receipt)["discovery"],
        first_model["discovery"]
    );
    let [empty] = control_rows.as_slice() else {
        panic!("expected one empty-history episode");
    };
    assert_eq!(empty["recalled_episodes"], serde_json::json!([]));
    assert_eq!(
        empty["outcome"]["content"].as_str().map(str::trim),
        Some("I do not know."),
        "empty history must produce an explicit unknown answer"
    );
}
