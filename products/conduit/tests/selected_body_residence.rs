//! Real public CLI/Owner and file effects with synthetic release/admission
//! metadata. These are CPU fixtures, not release or authenticated recorder proof.
#![cfg(target_os = "linux")]
#[path = "selected_body_residence/fixture.rs"]
mod fixture;
use fixture::{success, Fixture, JSON};
use serde_json::{json, Value};
use std::fs;
fn commands(payload: Option<&str>) -> Vec<Value> {
    vec![
        json!({"operation":"plan"}),
        json!({"operation":"residence-run","json":payload,"maximum_millis":5000}),
        json!({"operation":"close"}),
    ]
}
fn result(values: &[Value]) -> &Value {
    values
        .iter()
        .find(|v| v["schema"] == "conduit.body/residence-result@1")
        .expect("actual public residence result")
}
fn bytes(value: &Value) -> Vec<u8> {
    serde_json::from_value(value.clone()).unwrap()
}
fn optional_reference(value: &Value) -> Option<conduit_core::BoundedResourceRef> {
    use conduit_core::{StructuredInfoValue, StructuredInfoValueShape};
    let value = StructuredInfoValue::from_canonical_bytes(&bytes(value)).unwrap();
    match value.shape() {
        StructuredInfoValueShape::Variant {
            tag: "some",
            payload,
        } => {
            let StructuredInfoValueShape::Leaf(bytes) = payload.shape() else {
                panic!("opaque Ref leaf")
            };
            Some(conduit_core::BoundedResourceRef::decode(bytes).unwrap())
        }
        StructuredInfoValueShape::Variant { tag: "none", .. } => None,
        _ => panic!("canonical optional Current"),
    }
}
#[test]
#[ignore = "requires release-sized CLI; cargo xtask prove environment residence-owner"]
fn public_selected_owner_commits_exact_reference_and_occupied_retry_preserves_state() {
    let fixture = Fixture::new(true);
    success(fixture.configure());
    let mut create = commands(Some(JSON));
    create[1]["expected_current"] = json!("absent");
    let first = success(fixture.owner(&create));
    let committed = result(&first);
    assert_eq!(committed["completion"], "published");
    assert_eq!(optional_reference(&committed["initial_current"]), None);
    assert_eq!(
        optional_reference(&committed["committed_current"]),
        Some(fixture.reference.clone())
    );
    assert_eq!(
        bytes(&committed["reference"]),
        fixture.reference.encode().unwrap()
    );
    let files = fixture.stored_files();
    assert!(
        !files.is_empty(),
        "actual selected publication created no file"
    );
    let original: Vec<_> = files
        .iter()
        .map(|p| (p.clone(), fs::read(p).unwrap()))
        .collect();
    assert!(
        original
            .iter()
            .any(|(_, b)| b.windows(JSON.len()).any(|w| w == JSON.as_bytes())),
        "actual selected file does not contain original JSON"
    );
    let first_truth = first.last().unwrap();
    assert!(first_truth["realization"].is_null());
    assert!(!first_truth["last_execution"].is_null());
    fn state_files(
        root: &std::path::Path,
    ) -> std::collections::BTreeMap<std::path::PathBuf, Vec<u8>> {
        let mut files = std::collections::BTreeMap::new();
        for entry in fs::read_dir(root).unwrap() {
            let path = entry.unwrap().path();
            assert!(!path.is_symlink());
            if path.is_dir() {
                files.extend(state_files(&path));
            } else {
                files.insert(path.clone(), fs::read(path).unwrap());
            }
        }
        files
    }
    let old_state = state_files(&fixture.root.join("body-state"));
    assert!(!old_state.is_empty(), "actual Body State was not persisted");
    // A stale comparison must fail before the snapshot operation can even
    // encounter the already occupied file. Explicit invalid values must
    // never deserialize as the backward-compatible omitted condition.
    let mut attempts = vec![json!({"operation":"plan"})];
    for condition in [
        Value::Null,
        json!("unconditional"),
        json!({"exact":[]}),
        json!({"exact":vec![1u8; 1025]}),
        json!("absent"),
        json!({"exact":committed["initial_current"]}),
    ] {
        let mut request = create[1].clone();
        request["expected_current"] = condition;
        attempts.push(request);
    }
    attempts.push(json!({"operation":"close"}));
    let replies = success(fixture.owner(&attempts));
    let refusals: Vec<_> = replies
        .iter()
        .filter(|v| v["schema"] == "conduit.body/owner-refusal@1")
        .map(|v| v["message"].as_str().unwrap())
        .collect();
    assert_eq!(refusals.len(), 6, "{refusals:?}");
    assert!(
        refusals[4..].iter().all(|m| m.contains("StaleRecovery")),
        "{refusals:?}"
    );
    assert!(!replies
        .iter()
        .any(|v| v["schema"] == "conduit.body/residence-result@1"));
    assert_eq!(state_files(&fixture.root.join("body-state")), old_state);
    assert_eq!(fixture.stored_files().len(), original.len());
    let mut retry = commands(Some(JSON));
    retry[1]["expected_current"] = json!({"exact":committed["committed_current"]});
    let second = success(fixture.owner(&retry));
    assert_eq!(
        state_files(&fixture.root.join("body-state")),
        old_state,
        "occupied publication changed durable State"
    );
    let refused = result(&second);
    assert_eq!(refused["completion"], "missing-commit");
    // Failure can retire the Play before initial Current delivery. Any frame
    // actually delivered must still name the old committed generation.
    if !refused["initial_current"].is_null() {
        assert_eq!(
            optional_reference(&refused["initial_current"]),
            Some(fixture.reference.clone())
        );
    }
    assert_eq!(refused["kernel_failure"]["code"], "host_call_failed");
    assert_eq!(refused["kernel_failure"]["detail"], 18);
    assert!(refused["committed_current"].is_null());
    assert!(refused["reference"].is_null());
    assert_eq!(committed["body_id"], refused["body_id"]);
    assert_eq!(
        first_truth["host"]["host_id"],
        second.last().unwrap()["host"]["host_id"]
    );
    assert_ne!(
        first_truth["host"]["boot_id"],
        second.last().unwrap()["host"]["boot_id"]
    );
    assert!(second.last().unwrap()["realization"].is_null());
    let after = fixture.stored_files();
    assert!(
        after.len() <= original.len() + 1,
        "one bounded failed attempt left multiple candidates"
    );
    for path in after
        .iter()
        .filter(|path| !original.iter().any(|(old, _)| old == *path))
    {
        assert!(
            path.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with(".pending-"),
            "failed publication created a new published generation: {path:?}"
        );
    }
    // The shared immutable-file protocol can retain an unselected candidate;
    // its presence is neither a new publication nor a cleanup-success claim.
    for (path, bytes) in original {
        assert_eq!(
            fs::read(path).unwrap(),
            bytes,
            "occupied attempt changed actual stored snapshot"
        );
    }
}
#[test]
#[ignore = "requires release-sized CLI; cargo xtask prove environment residence-owner"]
fn public_configuration_rejects_foreign_reference_and_owner_rejects_wrong_source_before_effect() {
    let fixture = Fixture::new(true);
    let original = fs::read_to_string(&fixture.source).unwrap();
    let mut foreign = fixture.reference.clone();
    foreign.lifetime.version = conduit_core::ResourceVersionIdentity::from_digest([20; 32]);
    fs::write(&fixture.source, fixture::source_text(true, &foreign)).unwrap();
    let output = fixture.configure();
    assert!(
        !output.status.success(),
        "foreign Source reference configured successfully"
    );
    assert!(fixture.stored_files().is_empty());
    fs::write(&fixture.source, &original).unwrap();
    success(fixture.configure());
    let wrong = fixture.root.join("different.conduit");
    fs::write(
        &wrong,
        original.replace("neutral-residence", "different-residence"),
    )
    .unwrap();
    let output = fixture.owner_source(&wrong, &commands(Some(JSON)));
    if output.status.success() {
        let values = success(output);
        assert!(values
            .iter()
            .any(|v| v["schema"] == "conduit.body/owner-refusal@1"));
        assert!(!values
            .iter()
            .any(|v| v["schema"] == "conduit.body/residence-result@1"));
    }
    assert!(fixture.stored_files().is_empty());
}
#[test]
#[ignore = "requires release-sized CLI; cargo xtask prove environment residence-owner"]
fn public_readonly_neutral_body_recovers_none_without_json_fore_and_refuses_payload() {
    let fixture = Fixture::new(false);
    success(fixture.configure());
    let first = success(fixture.owner(&commands(None)));
    let recovered = result(&first);
    assert_eq!(recovered["completion"], "recovered", "{recovered}");
    assert!(recovered["reference"].is_null());
    assert_eq!(optional_reference(&recovered["initial_current"]), None);
    assert!(recovered["committed_current"].is_null());
    assert!(fixture.stored_files().is_empty());
    let output = fixture.owner(&commands(Some(JSON)));
    let values = success(output);
    assert!(
        values
            .iter()
            .any(|v| v["schema"] == "conduit.body/owner-refusal@1"),
        "readonly mode accepted a JSON Fore"
    );
    assert!(!values
        .iter()
        .any(|v| v["schema"] == "conduit.body/residence-result@1"));
    assert!(fixture.stored_files().is_empty());
}

fn select_readonly(fixture: &Fixture) {
    fs::write(
        &fixture.source,
        fixture::source_text(false, &fixture.reference),
    )
    .unwrap();
    fs::write(
        &fixture.host,
        fixture::host_text(&fixture.root, false, &fixture.reference),
    )
    .unwrap();
}
fn tuple(fixture: &Fixture) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    [
        "installation.json",
        "body/biography.json",
        "body/source.conduit",
        "body/workset-sources.json",
    ]
    .into_iter()
    .filter_map(|p| {
        let path = fixture.state.join(p);
        path.exists().then(|| {
            let bytes = fs::read(&path).unwrap();
            (path, bytes)
        })
    })
    .collect()
}
#[test]
#[ignore = "requires release-sized CLI; cargo xtask prove environment residence-owner"]
fn public_stopped_readonly_transition_recovers_same_body_reference_on_new_boot() {
    let fixture = Fixture::new(true);
    success(fixture.configure());
    let published = success(fixture.owner(&commands(Some(JSON))));
    let old = published.last().unwrap();
    select_readonly(&fixture);
    success(fixture.configure());
    let installation: Value =
        serde_json::from_slice(&fs::read(fixture.state.join("installation.json")).unwrap())
            .unwrap();
    let revision: Value =
        serde_json::from_slice(&fs::read(fixture.state.join("body/biography.json")).unwrap())
            .unwrap();
    assert_eq!(revision["body_id"], old["biography"]["body_id"]);
    assert!(
        revision["body"]["workload_revision"].as_u64().unwrap()
            > old["biography"]["body"]["workload_revision"]
                .as_u64()
                .unwrap()
    );
    assert!(
        installation["selected_host_configuration"]["residence_source"]
            .as_str()
            .unwrap()
            .contains("keep ResourceRef?")
    );
    let recovered = success(fixture.owner(&commands(None)));
    let recovery = result(&recovered);
    assert_eq!(recovery["completion"], "recovered");
    assert_eq!(
        optional_reference(&recovery["initial_current"]),
        Some(fixture.reference.clone())
    );
    assert_eq!(recovery["body_id"], result(&published)["body_id"]);
    assert_ne!(
        recovered.last().unwrap()["host"]["boot_id"],
        old["host"]["boot_id"]
    );
    assert_eq!(
        recovered.last().unwrap()["last_execution"]["committed_fore_count"],
        1
    );
    let history = success(fixture.owner(&[
        json!({"operation":"execution-history"}),
        json!({"operation":"close"}),
    ]));
    let text = serde_json::to_string(&history).unwrap();
    assert!(
        text.contains(
            old["last_execution"]["play"]["active_play_id"]
                .as_str()
                .unwrap()
        ),
        "previous actual publication execution lost from archive"
    );
}
#[test]
#[ignore = "requires release-sized CLI; cargo xtask prove environment residence-owner"]
fn refused_stopped_transition_preserves_complete_old_tuple_and_remains_executable() {
    let fixture = Fixture::new(true);
    success(fixture.configure());
    success(fixture.owner(&commands(Some(JSON))));
    let old = tuple(&fixture);
    select_readonly(&fixture);
    for changed in [
        fixture::source_text(false, &fixture.reference).replace("seed", "other"),
        fixture::source_text(false, &fixture.reference).replace("1KiB", "2KiB"),
    ] {
        fs::write(&fixture.source, changed).unwrap();
        assert!(!fixture.configure().status.success());
        for (path, bytes) in &old {
            assert_eq!(
                &fs::read(path).unwrap(),
                bytes,
                "refusal changed {}",
                path.display()
            );
        }
        assert!(!fixture.state.join("body/owner-transaction.json").exists());
    }
    select_readonly(&fixture);
    let foreign = fixture.root.join("other-state");
    fs::create_dir(&foreign).unwrap();
    let host = fixture::host_text(&fixture.root, false, &fixture.reference).replace(
        fixture.root.join("body-state").to_str().unwrap(),
        foreign.to_str().unwrap(),
    );
    fs::write(&fixture.host, host).unwrap();
    assert!(!fixture.configure().status.success());
    for (path, bytes) in &old {
        assert_eq!(&fs::read(path).unwrap(), bytes);
    }
    assert_eq!(fs::read_dir(foreign).unwrap().count(), 0);
    fs::write(
        &fixture.source,
        fixture::source_text(true, &fixture.reference),
    )
    .unwrap();
    let retained =
        success(fixture.owner(&[json!({"operation":"inspect"}), json!({"operation":"close"})]));
    assert_eq!(
        retained[0]["biography"]["body_id"],
        serde_json::from_slice::<Value>(
            &old.iter()
                .find(|(p, _)| p.ends_with("biography.json"))
                .unwrap()
                .1
        )
        .unwrap()["body_id"]
    );
}
#[test]
#[ignore = "requires release-sized CLI; cargo xtask prove environment residence-owner"]
fn interrupted_transition_journal_replays_selection_sources_and_same_body_together() {
    let fixture = Fixture::new(true);
    success(fixture.configure());
    let published = success(fixture.owner(&commands(Some(JSON))));
    let old = tuple(&fixture);
    select_readonly(&fixture);
    success(fixture.configure());
    let read = |name: &str| {
        serde_json::from_slice::<Value>(&fs::read(fixture.state.join(name)).unwrap()).unwrap()
    };
    let biography = read("body/biography.json");
    let installation = read("installation.json");
    let sources = read("body/workset-sources.json");
    let admissions = fixture.state.join("body/admission.json");
    let admissions = admissions
        .exists()
        .then(|| serde_json::from_slice::<Value>(&fs::read(admissions).unwrap()).unwrap());
    // Reconstitute the actual committed tuple in the ordinary WAL schema, then
    // model interruption with old public files. This is replay, not power-loss proof.
    let journal = json!({"schema":"conduit.body/owner-transaction@1","biography":biography,
        "installation":installation,"last_execution":published.last().unwrap()["last_execution"],
        "execution_custody":null,"admissions":admissions,"admission_custody":null,
        "source":null,"workset_sources":sources,"archives":[]});
    // Configure itself must recover a mixed tuple: commit has published the
    // new biography/Sources, while Installation still carries the old digest.
    // Reading Installation first would reject it before reaching WAL recovery.
    let old_installation = &old
        .iter()
        .find(|(p, _)| p.ends_with("installation.json"))
        .unwrap()
        .1;
    let old_biography = &old
        .iter()
        .find(|(p, _)| p.ends_with("biography.json"))
        .unwrap()
        .1;
    assert_ne!(
        read("body/biography.json"),
        serde_json::from_slice::<Value>(old_biography).unwrap()
    );
    fs::write(fixture.state.join("installation.json"), old_installation).unwrap();
    fs::write(
        fixture.state.join("body/owner-transaction.json"),
        serde_json::to_vec(&journal).unwrap(),
    )
    .unwrap();
    success(fixture.configure());
    assert!(!fixture.state.join("body/owner-transaction.json").exists());
    assert_eq!(
        read("installation.json")["selected_host_configuration"],
        journal["installation"]["selected_host_configuration"]
    );
    assert_eq!(read("body/biography.json"), journal["biography"]);
    assert_eq!(
        read("body/workset-sources.json"),
        journal["workset_sources"]
    );
    // Independently restore the old files and their absence before ordinary
    // body own. Recreating the missing complete Source inventory must require
    // replaying the journal, not agreement with an already-new file.
    let inventory = fixture.state.join("body/workset-sources.json");
    if !old.iter().any(|(path, _)| path == &inventory) {
        fs::remove_file(&inventory).unwrap();
        assert!(!inventory.exists());
    }
    // Neither scenario pretends to be physical power loss.
    for (path, bytes) in old {
        fs::write(path, bytes).unwrap();
    }
    fs::write(
        fixture.state.join("body/owner-transaction.json"),
        serde_json::to_vec(&journal).unwrap(),
    )
    .unwrap();
    let recovered = success(fixture.owner(&commands(None)));
    assert_eq!(result(&recovered)["completion"], "recovered");
    assert_eq!(
        optional_reference(&result(&recovered)["initial_current"]),
        Some(fixture.reference.clone())
    );
    assert_eq!(result(&recovered)["body_id"], result(&published)["body_id"]);
    assert!(!fixture.state.join("body/owner-transaction.json").exists());
    assert_eq!(
        read("installation.json")["selected_host_configuration"],
        journal["installation"]["selected_host_configuration"]
    );
    assert_eq!(
        read("body/workset-sources.json"),
        journal["workset_sources"]
    );
}
