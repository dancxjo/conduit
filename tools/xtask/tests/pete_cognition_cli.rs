//! Operator trigger admission is finite and checked before provider acquisition.
use std::process::Command;
#[cfg(unix)]
#[path = "pete_cognition_cli/model_inventory.rs"]
mod model_inventory;
#[path = "../../../targets/std/tests/pete_live_model_selection/mod.rs"]
mod pete_live_model_selection;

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
#[ignore = "requires loopback Ollama with gemma3:latest already installed"]
fn live_cadenced_operator_recalls_across_a_replacement_host() {
    let selection = pete_live_model_selection::Selection::from_environment("gemma3:latest", 6144);
    let memory = selection.memory_mib.to_string();
    let model_command = |receipt: &std::path::Path| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_xtask"));
        command
            .args([
                "prove",
                "pete",
                "std-cognition",
                "--model",
                &selection.name,
                "--model-memory-mib",
                &memory,
                "--model-receipt-out",
            ])
            .arg(receipt);
        if let Some(digest) = &selection.digest {
            command.args(["--expected-model-digest", digest]);
        }
        command
    };
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "conduit-live-cadenced-cli-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir(&root).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let root = Cleanup(root);
    let check_receipt = |receipt: &str| {
        let bytes = std::fs::read(root.0.join(receipt)).unwrap();
        let selected = serde_json::from_slice::<serde_json::Value>(&bytes).unwrap();
        println!("CONDUIT_MODEL_QUALIFICATION_RECEIPT={selected}");
        assert_eq!(selected["requested_model"], selection.name);
        assert_eq!(
            selected["initialized_offer"]["limits"]["admitted_memory_mib"],
            selection.memory_mib
        );
        if let Some(digest) = &selection.digest {
            assert_eq!(
                selected["initialized_offer"]["identity"]["model_content_identity"],
                digest.as_str()
            );
        }
    };
    let checkpoint = root.0.join("memory");
    let first_archive = root.0.join("first.jsonl");
    let first_replay = root.0.join("first-replay.json");
    let first = model_command(&root.0.join("first-model.json"))
        .args(["--retain", "--checkpoint-dir"])
        .arg(&checkpoint)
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
    check_receipt("first-model.json");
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
    let second = model_command(&root.0.join("second-model.json"))
        .arg("--checkpoint-dir")
        .arg(&checkpoint)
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
    check_receipt("second-model.json");
    let second_rows = rows(&second_archive);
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
    let replay = |path: &std::path::Path| {
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(path).unwrap()).unwrap()
    };
    let first_view = replay(&first_replay);
    let second_view = replay(&second_replay);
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
}
