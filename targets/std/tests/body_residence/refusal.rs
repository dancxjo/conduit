//! Pre-Play refusal preserves prior State. Post-commit output pressure does not
//! promise rollback: recovery must tell the actual committed truth instead.
use super::*;
use conduit_core::*;
use std::sync::Arc;

#[test]
fn invalid_fore_missing_and_foreign_selection_refuse_before_start() {
    let root = qualification::directories();
    let (mut host, selected, session, _) =
        qualification::prepare(root.path(), "boot/refusal", 1, None, 1);
    let before = residence::images(root.path());
    let valid = execution::input(residence::JSON);
    let inputs = [
        vec![],
        vec![conduit_std_host::ExternalForeInput {
            front_port_id: "foreign".into(),
            ..valid.clone()
        }],
        vec![valid.clone(), valid.clone()],
        vec![conduit_std_host::ExternalForeInput {
            bytes: vec![b' '; 4097],
            ..valid.clone()
        }],
    ];
    for input in inputs {
        let result = execution::run(
            &mut host,
            &session,
            &root.path().join("state"),
            Some(&selected),
            &input,
            2,
            2,
            false,
        );
        assert!(result.report.is_err());
        assert!(!result.started);
        assert!(!result.timer.started());
        assert!(result.output.values.is_empty());
        assert_eq!(residence::images(root.path()), before);
    }
    let foreign_facts = residence::selected(
        &root.path().join("snapshots"),
        "boot/refusal",
        residence::reference(1),
        true,
    );
    let foreign = Arc::new(
        conduit_std_host::json_snapshot_file::SelectedJsonSnapshotResidence::prepare_for_base(
            std::fs::File::open(root.path().join("snapshots")).unwrap(),
            foreign_facts.reference().clone(),
            foreign_facts.authority().clone(),
            foreign_facts.local_reference().clone(),
            selected.base_id().clone(),
        )
        .unwrap(),
    );
    let different_custody = Arc::new(
        conduit_std_host::json_snapshot_file::SelectedJsonSnapshotResidence::prepare_for_base(
            std::fs::File::open(root.path().join("snapshots")).unwrap(),
            selected.reference().clone(),
            selected.authority().clone(),
            selected.local_reference().clone(),
            selected.base_id().clone(),
        )
        .unwrap(),
    );
    for selection in [
        None,
        Some(foreign.as_ref()),
        Some(different_custody.as_ref()),
    ] {
        let result = execution::run(
            &mut host,
            &session,
            &root.path().join("state"),
            selection,
            std::slice::from_ref(&valid),
            2,
            2,
            false,
        );
        assert!(result.report.is_err());
        assert!(!result.started);
        assert!(!result.timer.started());
        assert_eq!(residence::images(root.path()), before);
    }
}

#[test]
fn precancel_and_failed_publication_preserve_previously_committed_seed() {
    let root = qualification::directories();
    let (mut host, selected, session, _) =
        qualification::prepare(root.path(), "boot/initial", 1, None, 1);
    let first = execution::run(
        &mut host,
        &session,
        &root.path().join("state"),
        Some(&selected),
        &[execution::input(residence::JSON)],
        2,
        2,
        false,
    );
    let report = first.report.unwrap();
    assert!(!matches!(
        report.report().terminal,
        TerminalDisposition::Failed { .. }
    ));
    first.timer.assert_no_play_allocation();
    let previous = body::retained(&session, report.report());
    drop(report);
    drop(first.output);
    drop(host);
    let before = residence::images(root.path());
    for precancel in [true, false] {
        let (mut host, selected, next, _) = qualification::prepare(
            root.path(),
            if precancel {
                "boot/precancel"
            } else {
                "boot/invalid-json"
            },
            2,
            Some(previous.clone()),
            2,
        );
        let bytes = if precancel {
            residence::JSON
        } else {
            b"{not-json"
        };
        let result = execution::run(
            &mut host,
            &next,
            &root.path().join("state"),
            Some(&selected),
            &[execution::input(bytes)],
            2,
            2,
            precancel,
        );
        if precancel {
            let error = result
                .report
                .err()
                .expect("pre-cancellation refuses before Started");
            assert!(error.contains("cancelled before preparation"), "{error}");
            assert!(!result.started);
            assert!(!result.timer.started());
        } else {
            let report = result.report.unwrap();
            assert!(
                matches!(report.report().terminal, TerminalDisposition::Failed { .. }),
                "{:?}",
                report.report()
            );
            assert_eq!(
                report.report().kernel_failure.map(|f| f.code),
                Some(conduit_kernel::FailureCode::InvalidInput)
            );
            result.timer.assert_no_play_allocation();
        }
        assert_eq!(residence::images(root.path()), before);
        qualification::recover(
            root.path(),
            previous.clone(),
            Some(&residence::reference(1)),
            if precancel {
                "boot/after-precancel"
            } else {
                "boot/after-refusal"
            },
        );
    }
}

#[test]
fn current_history_pressure_is_machine_failure_not_state_rollback() {
    let root = qualification::directories();
    let (mut host, selected, session, compiled) =
        qualification::prepare(root.path(), "boot/pressure", 1, None, 1);
    let result = execution::run(
        &mut host,
        &session,
        &root.path().join("state"),
        Some(&selected),
        &[execution::input(residence::JSON)],
        1,
        usize::MAX,
        false,
    );
    assert!(result.started);
    let report = result.report.unwrap();
    assert!(
        matches!(report.report().terminal, TerminalDisposition::Failed { .. }),
        "{:?}",
        report.report()
    );
    assert_eq!(
        report.report().kernel_failure,
        Some(conduit_kernel::Failure {
            code: conduit_kernel::FailureCode::StorageExhausted,
            detail: 1,
        })
    );
    assert_eq!(result.output.values.len(), 1);
    assert_eq!(
        result.output.values[0].bytes.as_ref(),
        execution::expected(&compiled, None)
    );
    result.timer.assert_no_play_allocation();
    let retained = body::retained(&session, report.report());
    drop(report);
    qualification::recover(
        root.path(),
        retained,
        Some(selected.reference()),
        "boot/after-current-pressure",
    );
}

#[test]
fn selected_initializer_refuses_missing_json_custody() {
    let root = qualification::directories();
    let compiled = source::compile(Some(&residence::reference(1)));
    let before = residence::images(root.path());
    assert!(host::initialize(&compiled, root.path(), "boot/missing-selection", None).is_err());
    assert_eq!(residence::images(root.path()), before);
}

#[test]
fn wrong_valid_resolved_base_and_replaced_state_directory_refuse_before_play() {
    let root = qualification::directories();
    let original = Arc::new(residence::selected(
        &root.path().join("snapshots"),
        "boot/wrong-base",
        residence::reference(1),
        false,
    ));
    let compiled = source::compile(Some(original.reference()));
    // Both names are valid actual Make-style IDs; whichever is not selected
    // must still refuse instead of silently rebinding caller custody.
    let (host, actual) = host::initialize(
        &compiled,
        root.path(),
        "boot/wrong-base",
        Some(original.clone()),
    )
    .unwrap();
    let actual = actual.unwrap();
    let wrong = if actual.base_id().as_str() == "base/0" {
        "base/1"
    } else {
        "base/0"
    };
    assert!(host::initialize_with_base(
        &compiled,
        root.path(),
        "boot/wrong-base",
        Some(original),
        Some(wrong)
    )
    .is_err());
    drop(host);
    let (mut host, selected, session, _) =
        qualification::prepare(root.path(), "boot/replaced-directory", 1, None, 1);
    std::fs::rename(
        root.path().join("state"),
        root.path().join("original-state"),
    )
    .unwrap();
    std::fs::create_dir(root.path().join("state")).unwrap();
    let before = residence::images(root.path());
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
    assert!(result.report.is_err());
    assert!(!result.started);
    assert!(!result.timer.started());
    assert_eq!(residence::images(root.path()), before);
}

#[test]
fn delayed_publication_requires_the_reviewed_current_before_play() {
    use conduit_std_host::body_execution::StatePrecondition;
    let root = qualification::directories();
    let (mut host, selected, session, compiled) =
        qualification::prepare(root.path(), "boot/seed", 1, None, 1);
    let state = root.path().join("state");
    let input = [execution::input(residence::JSON)];
    let first = execution::run_guarded(
        &mut host,
        &session,
        &state,
        Some(&selected),
        &input,
        2,
        2,
        false,
        Some(StatePrecondition::Absent),
    );
    let report = first.report.unwrap();
    first.timer.assert_no_play_allocation();
    let previous = body::retained(&session, report.report());
    let expected = execution::expected(&compiled, Some(selected.reference()));
    let stale = execution::expected(&compiled, Some(&residence::reference(9)));
    let before = residence::images(root.path());
    let (mut writer, next, play, _) =
        qualification::prepare(root.path(), "boot/delayed", 2, Some(previous), 2);
    for condition in [StatePrecondition::Absent, StatePrecondition::Exact(&stale)] {
        let rejected = execution::run_guarded(
            &mut writer,
            &play,
            &state,
            Some(&next),
            &input,
            2,
            2,
            false,
            Some(condition),
        );
        let error = rejected.report.err().unwrap();
        assert!(error.contains("StaleRecovery"), "{error}");
        assert!(!rejected.started && !rejected.timer.started());
        assert!(rejected.output.values.is_empty());
        assert_eq!(residence::images(root.path()), before);
    }
    let accepted = execution::run_guarded(
        &mut writer,
        &play,
        &state,
        Some(&next),
        &input,
        2,
        2,
        false,
        Some(StatePrecondition::Exact(&expected)),
    );
    accepted.report.unwrap();
    accepted.timer.assert_no_play_allocation();
    assert_eq!(accepted.output.values[0].bytes.as_ref(), expected);
    assert_eq!(
        accepted.output.values[1].bytes.as_ref(),
        execution::expected(&compiled, Some(next.reference()))
    );
}
