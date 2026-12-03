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
    let first = success(fixture.owner(&commands(Some(JSON))));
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
    let second = success(fixture.owner(&commands(Some(JSON))));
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
