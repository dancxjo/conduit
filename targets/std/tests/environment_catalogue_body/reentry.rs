//! Same actual Body/State across a new process and Boot; no producer ACK.
use super::*;
use conduit_core::*;
use std::{path::Path, process::Command, sync::Arc};

pub(super) fn publish(root: &Path) -> conduit_body::Body {
    let (mut host, selected, session, compiled) =
        fixture::prepare(root, "boot/catalogue-publish", None, 1, true);
    let selected = selected.unwrap();
    assert_eq!(compiled.plot.input_bindings.len(), 1);
    assert_eq!(
        compiled.plot.input_bindings[0].front_port_id.as_str(),
        "catalog"
    );
    let result = execution::run(
        &mut host,
        &session,
        &root.join("state"),
        Some(&selected),
        &[fixture::input(fixture::json(1))],
        2,
        2,
        false,
    );
    let report = result.report.unwrap();
    assert!(
        !matches!(report.report().terminal, TerminalDisposition::Failed { .. }),
        "{:?}",
        report.report()
    );
    result.timer.assert_no_play_allocation();
    assert_eq!(result.output.values.len(), 2);
    assert_eq!(
        result.output.values[0].bytes.as_ref(),
        execution::expected(&compiled, None)
    );
    assert_eq!(
        result.output.values[1].bytes.as_ref(),
        execution::expected(&compiled, Some(&fixture::reference()))
    );
    let retained = body::retained(&session, report.report());
    let read = source::compile(None);
    assert!(read.plot.input_bindings.is_empty());
    let (read_host, _) = host::initialize(&read, root, "boot/catalogue-identity", None).unwrap();
    assert_eq!(
        body::seed_identity(&session.current_plan().plots[0].plan),
        body::seed_identity(&body::plan(&read, read_host.advertisement(), None))
    );
    retained
}

pub(super) fn recover(
    root: &Path,
    previous: conduit_body::Body,
    expected: Option<&BoundedResourceRef>,
    boot: &str,
    sequence: u64,
) -> (conduit_body::Body, Option<BoundedResourceRef>) {
    let expected_body = previous.body_id.clone();
    let (mut host, selected, session, compiled) =
        fixture::prepare(root, boot, Some(previous), sequence, false);
    assert_eq!(session.wake().body_id, expected_body);
    assert_eq!(host.advertisement().boot_id.as_str(), boot);
    assert!(selected.is_none());
    assert!(
        compiled.plot.input_bindings.is_empty(),
        "unchanged original read-only Source"
    );
    let result = execution::run(
        &mut host,
        &session,
        &root.join("state"),
        None,
        &[],
        1,
        1,
        false,
    );
    let report = result.report.unwrap();
    assert!(
        !matches!(report.report().terminal, TerminalDisposition::Failed { .. }),
        "{:?}",
        report.report()
    );
    assert!(result.started);
    result.timer.assert_no_play_allocation();
    assert_eq!(result.output.values.len(), 1);
    assert_eq!(
        result.output.values[0].bytes.as_ref(),
        execution::expected(&compiled, expected)
    );
    let current =
        StructuredInfoValue::from_canonical_bytes(&result.output.values[0].bytes).unwrap();
    let recovered = match current.shape() {
        StructuredInfoValueShape::Variant { tag: "none", .. } => None,
        StructuredInfoValueShape::Variant {
            tag: "some",
            payload,
        } => {
            let StructuredInfoValueShape::Leaf(bytes) = payload.shape() else {
                panic!("reference atom");
            };
            Some(BoundedResourceRef::decode(bytes).unwrap())
        }
        _ => panic!("exact optional reference"),
    };
    (body::retained(&session, report.report()), recovered)
}

#[test]
fn ordinary_catalogue_checkpoint_reenters_same_body_in_fresh_process() {
    let root = fixture::directories();
    let retained = publish(root.path());
    std::fs::write(
        root.path().join("body.json"),
        serde_json::to_vec(&retained).unwrap(),
    )
    .unwrap();
    let before = residence::images(root.path());
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "reentry::fresh_process_catalogue_recovery",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("CONDUIT_CATALOGUE_BODY_CHILD", root.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .any(|line| line.starts_with("test result: ok. 1 passed; 0 failed; 0 ignored;")),
        "child must execute exact helper"
    );
    print!("{}", String::from_utf8_lossy(&output.stdout));
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    println!(
        "fresh catalogue Body process: accepted recovered Current and immutable file readback"
    );
    assert_eq!(
        residence::images(root.path()),
        before,
        "recovery/readback do not mutate original files"
    );
    let (_, _, other, _) = fixture::prepare(root.path(), "boot/catalogue-foreign", None, 1, false);
    let other = body::abandon(&other, "catalogue-distinct");
    assert_ne!(other.body_id, retained.body_id);
    let _ = recover(
        root.path(),
        other,
        None,
        "boot/catalogue-foreign-recovery",
        10,
    );
}

#[test]
#[ignore = "fresh process invoked by ordinary_catalogue_checkpoint_reenters_same_body_in_fresh_process"]
fn fresh_process_catalogue_recovery() {
    let root = std::env::var_os("CONDUIT_CATALOGUE_BODY_CHILD").expect("parent-owned directory");
    let root = Path::new(&root);
    let original: conduit_body::Body =
        serde_json::from_slice(&std::fs::read(root.join("body.json")).unwrap()).unwrap();
    let (retained, recovered) = recover(
        root,
        original,
        Some(&fixture::reference()),
        "boot/catalogue-fresh-process",
        10,
    );
    read_immutable_catalogue(
        root,
        retained,
        recovered.expect("actual recovered Current reference"),
    );
}

fn read_immutable_catalogue(
    root: &Path,
    previous: conduit_body::Body,
    recovered: BoundedResourceRef,
) {
    let boot = "boot/catalogue-independent-read";
    let selection = Arc::new(residence::selected_operation(
        &root.join("snapshots"),
        boot,
        recovered.clone(),
        false,
        false,
    ));
    let compiled = source::file_readback(&recovered);
    let (mut host, selected) = host::initialize(&compiled, root, boot, Some(selection)).unwrap();
    let selected = selected.unwrap();
    let session = body::session(
        body::plan(&compiled, host.advertisement(), Some(&selected)),
        Some(previous),
        11,
        "catalogue-readback",
    );
    let input = conduit_std_host::ExternalForeInput {
        front_port_id: "reference".into(),
        track: ConnectionTrack::Payload,
        bytes: recovered.encode().unwrap(),
    };
    let result = execution::run(
        &mut host,
        &session,
        &root.join("state"),
        Some(&selected),
        &[input],
        1,
        2,
        false,
    );
    let report = result.report.unwrap();
    assert!(
        !matches!(report.report().terminal, TerminalDisposition::Failed { .. }),
        "{:?}",
        report.report()
    );
    result.timer.assert_no_play_allocation();
    assert_eq!(result.output.values.len(), 2);
    let json = result
        .output
        .values
        .iter()
        .find(|v| v.front_port_id.as_str() == "json")
        .unwrap();
    assert_eq!(json.bytes.as_ref(), fixture::json(1));
    let mut reader = catalogue::PreparedRecordingCatalogReader::default();
    reader
        .read(std::str::from_utf8(&json.bytes).unwrap())
        .unwrap();
    assert_eq!(reader.len(), 16);
    for (index, seed) in (1..=16).enumerate() {
        assert_eq!(
            reader.encoded_reference(index),
            Some(fixture::chunk(seed).encode().unwrap().as_slice())
        );
    }
    let current = result
        .output
        .values
        .iter()
        .find(|v| v.front_port_id.as_str() == "current")
        .unwrap();
    assert_eq!(
        current.bytes.as_ref(),
        execution::expected(&compiled, Some(&recovered))
    );
}
