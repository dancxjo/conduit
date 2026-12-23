use super::*;
use conduit_body::{Body, BodyPlanningSession};
use conduit_core::*;
use std::{path::Path, process::Command, sync::Arc};

pub(super) fn prepare(
    root: &Path,
    boot: &str,
    generation: u8,
    previous: Option<Body>,
    sequence: u64,
) -> (
    conduit_std_host::StdHost,
    Arc<conduit_std_host::json_snapshot_file::SelectedJsonSnapshotResidence>,
    BodyPlanningSession,
    source::Compiled,
) {
    let selected = Arc::new(residence::selected(
        &root.join("snapshots"),
        boot,
        residence::reference(generation),
        false,
    ));
    let compiled = source::compile(Some(selected.reference()));
    let (host, selected) = host::initialize(&compiled, root, boot, Some(selected)).unwrap();
    let selected = selected.unwrap();
    let plan = body::plan(&compiled, host.advertisement(), Some(&selected));
    let session = body::session(plan, previous, sequence, "residence");
    (host, selected, session, compiled)
}
pub(super) fn directories() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("snapshots")).unwrap();
    std::fs::create_dir(root.path().join("state")).unwrap();
    root
}
pub(super) fn recover(
    root: &Path,
    previous: Body,
    expected: Option<&BoundedResourceRef>,
    boot: &str,
) -> Option<BoundedResourceRef> {
    let compiled = source::compile(None);
    let (mut host, _) = host::initialize(&compiled, root, boot, None).unwrap();
    let plan = body::plan(&compiled, host.advertisement(), None);
    let session = body::session(plan, Some(previous), 10, "recovery");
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
    let value =
        StructuredInfoValue::from_canonical_bytes(result.output.values[0].bytes.as_ref()).unwrap();
    match value.shape() {
        StructuredInfoValueShape::Variant { tag: "none", .. } => None,
        StructuredInfoValueShape::Variant {
            tag: "some",
            payload,
        } => {
            let StructuredInfoValueShape::Leaf(bytes) = payload.shape() else {
                panic!("exact ResourceRef leaf")
            };
            Some(BoundedResourceRef::decode(bytes).unwrap())
        }
        _ => panic!("optional ResourceRef"),
    }
}

#[test]
fn selected_body_publication_recovers_exact_seed_in_fresh_process_and_boot() {
    let root = directories();
    let (mut host, selected, session, compiled) = prepare(root.path(), "boot/publish", 1, None, 1);
    let result = execution::run(
        &mut host,
        &session,
        &root.path().join("state"),
        Some(&selected),
        &[execution::input(residence::JSON)],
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
        execution::expected(&compiled, Some(selected.reference()))
    );
    assert!(!residence::images(&root.path().join("snapshots")).is_empty());
    std::fs::write(
        root.path().join("body.json"),
        serde_json::to_vec(&body::retained(&session, report.report())).unwrap(),
    )
    .unwrap();
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "qualification::fresh_process_recovery",
            "--ignored",
            "--nocapture",
        ])
        .env("CONDUIT_BODY_RESIDENCE_CHILD", root.path())
        .status()
        .unwrap();
    assert!(status.success());
    // A distinct actual born Body has no access to the first Body's State key.
    let read = source::compile(None);
    let (other_host, _) = host::initialize(&read, root.path(), "boot/distinct", None).unwrap();
    let other = body::session(
        body::plan(&read, other_host.advertisement(), None),
        None,
        1,
        "distinct",
    );
    recover(
        root.path(),
        body::abandon(&other, "distinct-proposal"),
        None,
        "boot/distinct-recovery",
    );
    // Same-Body readonly expansion preserves exact seed identity/type/limit.
    let recovered_plan = body::plan(&read, other_host.advertisement(), None);
    assert_eq!(
        body::seed_identity(&session.current_plan().plots[0].plan),
        body::seed_identity(&recovered_plan)
    );
}

#[test]
#[ignore = "fresh child process invoked by selected_body_publication_recovers_exact_seed_in_fresh_process_and_boot"]
fn fresh_process_recovery() {
    let root =
        std::env::var_os("CONDUIT_BODY_RESIDENCE_CHILD").expect("parent supplies owned fixture");
    let root = Path::new(&root);
    let body: Body =
        serde_json::from_slice(&std::fs::read(root.join("body.json")).unwrap()).unwrap();
    let recovered = recover(
        root,
        body.clone(),
        Some(&residence::reference(1)),
        "boot/fresh-child",
    )
    .expect("same Body recovers its exact committed reference");
    assert_eq!(
        super::readback::read(root, body, recovered, 11, |_, _, _| ()).0,
        residence::JSON
    );
}
