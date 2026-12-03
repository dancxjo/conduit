//! Application failures cannot update the seed before actual publication.
use super::*;
use conduit_core::*;

#[test]
fn catalogue_refusal_and_precancellation_preserve_committed_body_seed() {
    for mode in ["malformed", "precancel", "occupied"] {
        // Each independent refusal has its own finite Body Sign history. Do
        // not accumulate unrelated scenarios until that separate bound fills.
        let root = fixture::directories();
        let mut previous = reentry::publish(root.path());
        let committed = residence::images(root.path());
        let (mut host, selected, session, _) = fixture::prepare(
            root.path(),
            &format!("boot/catalogue-{mode}"),
            Some(previous),
            2,
            true,
        );
        let selected = selected.unwrap();
        let bytes = match mode {
            "malformed" => b"{not-json".to_vec(),
            "occupied" => fixture::json(2),
            _ => fixture::json(1),
        };
        let result = execution::run(
            &mut host,
            &session,
            &root.path().join("state"),
            Some(&selected),
            &[fixture::input(bytes)],
            2,
            2,
            mode == "precancel",
        );
        if mode == "precancel" {
            let error = result
                .report
                .err()
                .expect("refuse pre-cancel before Started");
            assert!(error.contains("cancelled before preparation"), "{error}");
            assert!(!result.started);
            assert!(!result.timer.started());
            previous = body::abandon(&session, "catalogue-precancel");
        } else {
            let report = result.report.unwrap();
            assert!(
                matches!(report.report().terminal, TerminalDisposition::Failed { .. }),
                "{:?}",
                report.report()
            );
            let failure = report.report().kernel_failure.unwrap();
            assert_eq!(
                failure.code,
                if mode == "malformed" {
                    conduit_kernel::FailureCode::InvalidInput
                } else {
                    conduit_kernel::FailureCode::HostCallFailed
                }
            );
            if mode == "occupied" {
                assert_eq!(failure.detail, 18, "published name already exists");
            }
            result.timer.assert_no_play_allocation();
            assert!(result.output.values.iter().all(|v| v.bytes.as_ref()
                == execution::expected(
                    &source::compile(Some(&fixture::reference())),
                    Some(&fixture::reference())
                )));
            previous = body::retained(&session, report.report());
        }
        let after = residence::images(root.path());
        for (path, bytes) in &committed {
            assert_eq!(after.get(path), Some(bytes), "committed file {path:?}");
        }
        if mode != "occupied" {
            assert_eq!(after, committed);
        }
        // Failed nonreplacing publication may retain a staging candidate. That
        // is not committed content or an ACK and is not hidden by this test.
        let _ = reentry::recover(
            root.path(),
            previous,
            Some(&fixture::reference()),
            &format!("boot/catalogue-after-{mode}"),
            3,
        );
    }
}
