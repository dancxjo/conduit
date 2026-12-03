//! Actual selected Body preparation refuses pathname escape; this is not
//! isolation against a concurrently malicious owner of the directory.
use super::{body, execution, host, qualification, residence, source};
use conduit_std_host::state_value::{DurableStateBinding, FileDurableStateResidence};
use std::{
    os::unix::fs::{symlink, MetadataExt},
    path::{Path, PathBuf},
};

fn child(root: &Path, session: &conduit_body::BodyPlanningSession) -> PathBuf {
    let state = &session.current_plan().plots[0].plan.fragments[0].states[0];
    // The public original residence derives the existing on-disk key. This
    // fixture does not duplicate that hashing rule or author another protocol.
    FileDurableStateResidence::open(
        root,
        DurableStateBinding {
            body: session.wake().body_id.as_str().into(),
            state: state.state_id.clone(),
            value_kind: state.value_kind.clone(),
            maximum_value_bytes: state.maximum_value_bytes,
        },
    )
    .unwrap();
    let mut entries = std::fs::read_dir(root).unwrap();
    let child = entries.next().unwrap().unwrap().path();
    assert!(entries.next().is_none());
    child
}

#[test]
fn selected_body_refuses_child_current_and_candidate_symlinks_before_start() {
    for entry in ["child", "current", "candidate"] {
        let root = qualification::directories();
        let outside = tempfile::tempdir().unwrap();
        let victim = outside.path().join("victim");
        std::fs::write(&victim, b"must remain unchanged").unwrap();
        let compiled = source::compile(None);
        let (mut host, _) = host::initialize(&compiled, root.path(), "boot/escape", None).unwrap();
        let plan = body::plan(&compiled, host.advertisement(), None);
        let session = body::session(plan, None, 1, "escape");
        let state_root = root.path().join("state");
        let directory = child(&state_root, &session);
        if entry == "child" {
            std::fs::remove_dir(&directory).unwrap();
            symlink(outside.path(), &directory).unwrap();
        } else {
            symlink(&victim, directory.join(entry)).unwrap();
        }
        let result = execution::run(&mut host, &session, &state_root, None, &[], 1, 1, false);
        assert!(!result.started, "{entry}");
        assert!(!result.timer.started(), "{entry}");
        assert!(result.report.is_err(), "{entry}");
        assert_eq!(std::fs::read(&victim).unwrap(), b"must remain unchanged");
        assert_eq!(std::fs::read_dir(outside.path()).unwrap().count(), 1);
    }
}

#[test]
fn selected_body_replaces_candidate_hardlink_without_truncating_its_other_name() {
    let root = qualification::directories();
    let outside = tempfile::tempdir().unwrap();
    let victim = outside.path().join("victim");
    std::fs::write(&victim, b"unrelated original inode").unwrap();
    let victim_inode = std::fs::metadata(&victim).unwrap().ino();
    let (mut host, selected, session, _) =
        qualification::prepare(root.path(), "boot/hardlink", 11, None, 1);
    let state_root = root.path().join("state");
    let directory = child(&state_root, &session);
    std::fs::hard_link(&victim, directory.join("candidate")).unwrap();
    let result = execution::run(
        &mut host,
        &session,
        &state_root,
        Some(&selected),
        &[execution::input(residence::JSON)],
        2,
        2,
        false,
    );
    let report = result.report.unwrap();
    assert!(
        !matches!(
            report.report().terminal,
            conduit_core::TerminalDisposition::Failed { .. }
        ),
        "{:?}",
        report.report()
    );
    assert!(result.started);
    result.timer.assert_no_play_allocation();
    assert_eq!(std::fs::read(&victim).unwrap(), b"unrelated original inode");
    assert_eq!(std::fs::metadata(&victim).unwrap().ino(), victim_inode);
    assert_ne!(
        std::fs::metadata(directory.join("current")).unwrap().ino(),
        victim_inode
    );
    assert!(!directory.join("candidate").exists());
}
