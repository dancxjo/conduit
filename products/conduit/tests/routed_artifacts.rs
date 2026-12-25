use std::{
    fs,
    path::Path,
    process::{Command, Output},
};
fn run(dir: &Path, budget: Option<usize>) -> Output {
    let plot = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plots/hello/main.conduit");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_conduit"));
    cmd.arg("run").arg(plot).arg("--artifacts").arg(dir);
    if let Some(n) = budget {
        cmd.arg("--routed-bytes").arg(n.to_string());
    }
    cmd.output().unwrap()
}
fn inspect(path: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_conduit"))
        .arg("inspect")
        .arg(path)
        .output()
        .unwrap()
}
#[test]
fn installed_routes_are_opt_in_bounded_and_correlated() {
    let dir = std::env::temp_dir().join(format!("conduit-routed-{}", std::process::id()));
    let file = dir.join("routes.json");
    let short = run(&dir, Some(1));
    assert!(!short.status.success());
    assert!(!String::from_utf8_lossy(&short.stdout).contains("HELLO, WORLD."));
    assert!(!dir.exists());
    let output = run(&dir, Some(16 * 1024 * 1024));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("HELLO, WORLD."));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&dir).unwrap().permissions().mode() & 0o077, 0);
    }
    let original = fs::read(&file).unwrap();
    let artifact: serde_json::Value = serde_json::from_slice(&original).unwrap();
    let inventory = &artifact["inventory"];
    assert_eq!(
        inventory["source"],
        include_str!("../../../plots/hello/main.conduit")
    );
    let routes = inventory["routes"].as_array().unwrap();
    assert!(routes.len() >= 2);
    let uppercase = serde_json::to_value(b"HELLO, WORLD.".as_slice()).unwrap();
    assert!(routes.iter().any(|r| r["bytes"] == uppercase), "{routes:?}");
    let ok = inspect(&file);
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let text = String::from_utf8(ok.stdout).unwrap();
    assert_eq!(
        text.lines()
            .filter(|l| l.starts_with("kernel Sign "))
            .count(),
        routes.len()
    );
    assert!(!text.contains("HELLO, WORLD."));
    // Change content without updating the digest.
    let mut altered = artifact.clone();
    altered["inventory"]["routes"][0]["bytes"] = serde_json::json!([0]);
    fs::write(&file, serde_json::to_vec(&altered).unwrap()).unwrap();
    let bad = inspect(&file);
    assert!(!bad.status.success() && bad.stdout.is_empty());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("digest"));

    // Preserve canonical field ordering when recomputing a fresh digest.
    // This exercises the independent Plan and order checks.
    let original = std::str::from_utf8(&original).unwrap();
    let (_, tail) = original.split_once("\"inventory\":").unwrap();
    let (payload, _) = tail.rsplit_once(",\"digest\":").unwrap();
    let (head, records) = payload.rsplit_once("\"routes\":[").unwrap();
    let schema = artifact["schema"].as_str().unwrap();
    for (key, replacement, reason) in [
        ("port", serde_json::json!("foreign"), "sealed producer"),
        ("kind", serde_json::json!("foreign"), "sealed producer"),
        (
            "target",
            serde_json::json!({"Cord":"foreign"}),
            "sealed producer",
        ),
        (
            "kernel_sequence",
            routes[1]["kernel_sequence"].clone(),
            "Sign count or order",
        ),
        ("source", serde_json::json!("foreign"), "Source differs"),
    ] {
        let old = if key == "source" {
            &inventory[key]
        } else {
            &routes[0][key]
        };
        let before = format!("\"{key}\":{old}");
        let after = format!("\"{key}\":{replacement}");
        let changed = if key == "source" {
            payload.replacen(&before, &after, 1)
        } else {
            format!("{head}\"routes\":[{}", records.replacen(&before, &after, 1))
        };
        assert_ne!(payload, changed);
        let digest =
            serde_json::to_string(&conduit_core::semantic_digest(schema, changed.as_bytes()))
                .unwrap();
        let forged = format!(r#"{{"schema":"{schema}","inventory":{changed},"digest":{digest}}}"#);
        fs::write(&file, forged).unwrap();
        let bad = inspect(&file);
        assert!(!bad.status.success() && bad.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&bad.stderr).contains(reason),
            "{key} {bad:?}"
        );
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn installed_qualified_cancellation_routes_and_independently_replays() {
    struct Scratch(std::path::PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let root =
        std::env::temp_dir().join(format!("conduit-qualified-routed-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let root = Scratch(root);
    let source = include_str!("fixtures/qualified_cancellation.conduit");
    let path = root.0.join("main.conduit");
    let run = |name: &str, source: &str, budget: usize| {
        fs::write(&path, source).unwrap();
        let artifacts = root.0.join(name);
        let output = Command::new(env!("CARGO_BIN_EXE_conduit"))
            .arg("run")
            .arg(&path)
            .arg("--artifacts")
            .arg(&artifacts)
            .arg("--routed-bytes")
            .arg(budget.to_string())
            .output()
            .unwrap();
        (output, artifacts)
    };
    let route_budget = 64 * 1024 * 1024;
    let (broad, artifacts) = run("broad", source, route_budget);
    assert!(
        broad.status.success(),
        "{}",
        String::from_utf8_lossy(&broad.stderr)
    );
    assert!(String::from_utf8_lossy(&broad.stdout).contains("certified"));
    let fresh = inspect(&artifacts.join("routes.json"));
    assert!(
        fresh.status.success(),
        "{}",
        String::from_utf8_lossy(&fresh.stderr)
    );
    let replay = String::from_utf8(fresh.stdout).unwrap();
    assert!(replay.contains("verified qualified replay input Sign"));
    assert!(replay.contains("binary64 0000000000000000"));
    assert!(replay.contains("representation binary32"));

    // Remove one complete retained route, recomputing the real inventory
    // digest. Preserve the untouched canonical record bytes (serde_json::Value
    // would reorder fields). The successful downstream text is still retained.
    let original = fs::read_to_string(artifacts.join("routes.json")).unwrap();
    let artifact: serde_json::Value = serde_json::from_str(&original).unwrap();
    let inventory = &artifact["inventory"];
    let routes = inventory["routes"].as_array().unwrap();
    let v5 = conduit_semantic_catalog::qualified_near_quantity_type()
        .profile()
        .unwrap()
        .value_kind()
        .as_str()
        .to_owned();
    let v1 = conduit_semantic_catalog::near_quantity_type()
        .profile()
        .unwrap()
        .value_kind()
        .as_str()
        .to_owned();
    let schema = artifact["schema"].as_str().unwrap();
    let (_, tail) = original.split_once("\"inventory\":").unwrap();
    let (payload, _) = tail.rsplit_once(",\"digest\":").unwrap();
    assert_eq!(
        artifact["digest"],
        serde_json::to_value(conduit_core::semantic_digest(schema, payload.as_bytes())).unwrap()
    );
    let (head, records) = payload.rsplit_once("\"routes\":[").unwrap();
    let records = records.strip_suffix("]}").unwrap();
    // Route is serialized with kernel_sequence first. No other nested field
    // contains that key. Check the raw segment count against parsed routes.
    let starts: Vec<_> = records
        .match_indices("{\"kernel_sequence\":")
        .map(|(at, _)| at)
        .collect();
    assert_eq!(starts.len(), routes.len());
    assert_eq!(starts[0], 0);
    for (name, kind, diagnostic) in [
        ("missing-output", &v5, "qualified replay unverified"),
        (
            "missing-incoming",
            &v1,
            "qualified producer input was not retained",
        ),
    ] {
        let indexes: Vec<_> = routes
            .iter()
            .enumerate()
            .filter(|(_, route)| route["kind"].as_str() == Some(kind.as_str()))
            .map(|(index, _)| index)
            .collect();
        let [index] = indexes.as_slice() else {
            panic!("expected a single {kind} route");
        };
        let (start, end) = if *index + 1 < starts.len() {
            (starts[*index], starts[*index + 1])
        } else {
            (starts[*index] - 1, records.len())
        };
        let changed = format!(
            "{head}\"routes\":[{}{}]}}",
            &records[..start],
            &records[end..]
        );
        let edited: serde_json::Value = serde_json::from_str(&changed).unwrap();
        let edited_routes = edited["routes"].as_array().unwrap();
        assert_eq!(edited_routes.len() + 1, routes.len());
        assert_eq!(
            edited_routes,
            &routes
                .iter()
                .enumerate()
                .filter(|(i, _)| i != index)
                .map(|(_, route)| route.clone())
                .collect::<Vec<_>>()
        );
        let digest =
            serde_json::to_string(&conduit_core::semantic_digest(schema, changed.as_bytes()))
                .unwrap();
        let packet = root.0.join(format!("{name}.json"));
        fs::write(
            &packet,
            format!(r#"{{"schema":"{schema}","inventory":{changed},"digest":{digest}}}"#),
        )
        .unwrap();
        let refusal = inspect(&packet);
        assert!(!refusal.status.success() && refusal.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&refusal.stderr).contains(diagnostic),
            "{name}: {refusal:?}"
        );
        if name == "missing-output" {
            // Remove the same Cord from the sealed Plan and its Play report,
            // then re-seal with the real canonical identity routines while
            // preserving the original Source/checked/expanded identities.
            // A standalone hash-valid Plan is not proof of its logical Source.
            let original_play: conduit_observatory::PlayArtifact =
                serde_json::from_value(inventory["play"].clone()).unwrap();
            let cord = routes[*index]["target"]["Cord"].as_str().unwrap();
            let old_play_json = serde_json::to_string(&original_play).unwrap();
            for (name, without_cord, route_payload, diagnostic) in [
                (
                    "missing-sealed-cord",
                    true,
                    changed.as_str(),
                    "checked Source Cord absent",
                ),
                (
                    "missing-connection-report",
                    false,
                    payload,
                    "expected qualified Cord connection report",
                ),
                ("noncompleted-play", false, payload, "Play did not complete"),
            ] {
                let mut altered_play = original_play.clone();
                if name == "noncompleted-play" {
                    // Adverse artifact, not a claim that this real broad
                    // execution was cancelled. A retained prefix cannot
                    // authorize completed-Play certification.
                    altered_play.play.lifecycle = conduit_observatory::PlanLifecycle::Cancelled;
                    altered_play.play.terminal_disposition =
                        Some(conduit_core::TerminalDisposition::Cancelled {
                            reason: conduit_core::CancellationReason::OperatorRequested,
                        });
                } else {
                    let reports = altered_play.play.connections.len();
                    altered_play
                        .play
                        .connections
                        .retain(|report| report.connection_id.as_str() != cord);
                    assert_eq!(altered_play.play.connections.len() + 1, reports);
                }
                if without_cord {
                    let plan = &altered_play.plan;
                    let mut fragments = plan.fragments.clone();
                    let connections = fragments[0].connections.len();
                    fragments[0]
                        .connections
                        .retain(|connection| connection.connection_id.as_str() != cord);
                    assert_eq!(fragments[0].connections.len() + 1, connections);
                    altered_play.plan = conduit_core::seal_plan_with_activation_entries(
                        conduit_core::PlotIdentity {
                            source_document_id: plan.source_document_id.clone(),
                            checked_plot_id: plan.checked_plot_id.clone(),
                            expanded_plot_id: plan.expanded_plot_id.clone(),
                        },
                        plan.completion_policy,
                        plan.realization_backs.clone(),
                        plan.activations.clone(),
                        fragments,
                    );
                    altered_play.identity = conduit_core::bind_active_play(
                        &altered_play.plan.plan_id,
                        &altered_play.identity.host_id,
                        &altered_play.identity.boot_id,
                        altered_play.identity.play_sequence,
                    );
                    altered_play.play.plan_id = altered_play.plan.plan_id.clone();
                    altered_play.play.active_play_id = altered_play.identity.active_play_id.clone();
                    assert_ne!(altered_play.plan.plan_id, original_play.plan.plan_id);
                }
                assert_eq!(
                    altered_play.plan.source_document_id,
                    original_play.plan.source_document_id
                );
                assert_eq!(
                    altered_play.plan.checked_plot_id,
                    original_play.plan.checked_plot_id
                );
                assert_eq!(
                    altered_play.plan.expanded_plot_id,
                    original_play.plan.expanded_plot_id
                );
                // Prove this is self-consistent under existing standalone
                // integrity checks; the refusal must come from Source coverage.
                conduit_observatory::validate_play_artifact(&altered_play).unwrap();
                let new_play_json = serde_json::to_string(&altered_play).unwrap();
                assert!(route_payload.starts_with(&format!("{{\"play\":{old_play_json},")));
                let changed = route_payload.replacen(&old_play_json, &new_play_json, 1);
                let digest = serde_json::to_string(&conduit_core::semantic_digest(
                    schema,
                    changed.as_bytes(),
                ))
                .unwrap();
                let packet = root.0.join(format!("{name}.json"));
                fs::write(
                    &packet,
                    format!(r#"{{"schema":"{schema}","inventory":{changed},"digest":{digest}}}"#),
                )
                .unwrap();
                let refusal = inspect(&packet);
                assert!(!refusal.status.success() && refusal.stdout.is_empty());
                assert!(
                    String::from_utf8_lossy(&refusal.stderr).contains(diagnostic),
                    "{name}: {refusal:?}"
                );
            }
        }
    }
    assert_eq!(
        fs::read_to_string(artifacts.join("routes.json")).unwrap(),
        original
    );

    let tight_source = source.replace("near computed 0.2Hz", "near computed 0.01Hz");
    let (tight, _) = run("tight", &tight_source, route_budget);
    assert!(!tight.status.success());
    assert!(!String::from_utf8_lossy(&tight.stdout).contains("certified"));
    let diagnostic = String::from_utf8_lossy(&tight.stderr);
    assert!(diagnostic.contains("114"), "{diagnostic}");

    let legacy_source = source.replace("near computed 0.2Hz <= 32768B", "near 0.2Hz");
    let (legacy, _) = run("legacy", &legacy_source, route_budget);
    assert!(!legacy.status.success());
    assert!(String::from_utf8_lossy(&legacy.stderr).contains("CND-FRM-045"));

    let exact_source = tight_source.replace("= (0.1Hz)", "= (0Hz)");
    let (exact, artifacts) = run("exact", &exact_source, route_budget);
    assert!(
        exact.status.success(),
        "{}",
        String::from_utf8_lossy(&exact.stderr)
    );
    assert!(String::from_utf8_lossy(&exact.stdout).contains("exact"));
    let exact_replay = inspect(&artifacts.join("routes.json"));
    assert!(
        exact_replay.status.success(),
        "{}",
        String::from_utf8_lossy(&exact_replay.stderr)
    );
    assert!(String::from_utf8_lossy(&exact_replay.stdout).contains("binary64 0000000000000000"));

    let outside_allowance = source.replace("= (0.1Hz)", "= (0.5Hz)");
    let (outside, _) = run("outside", &outside_allowance, route_budget);
    assert!(!outside.status.success());
    let diagnostic = String::from_utf8_lossy(&outside.stderr);
    assert!(
        diagnostic.contains("214") && diagnostic.contains("main/computation"),
        "{diagnostic}"
    );

    let (pressure, artifacts) = run("pressure", source, 1);
    assert!(!pressure.status.success());
    assert!(!String::from_utf8_lossy(&pressure.stdout).contains("certified"));
    assert!(!artifacts.exists());
}
