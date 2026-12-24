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
