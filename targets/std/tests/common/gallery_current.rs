//! Use the existing selected IMAGE residence Plot to keep only the current
//! manifest reference. The fixture carries the Body across process loss.
use conduit_body::{Body, BodyBiographyEvidence as History, BodyMembership, BodyPlanningSession};
use conduit_core::*;
use conduit_std_host::body_execution::BodyRunReport;
use conduit_std_host::hosted_vector_search::snapshot::ExactVectorSnapshot;
use std::{path::Path, sync::Arc};
#[path = "../body_residence/allocation.rs"]
pub(crate) mod allocation;
#[allow(dead_code)]
#[path = "../body_residence/body.rs"]
mod body;
#[path = "../body_residence/execution.rs"]
mod execution;
#[allow(dead_code)]
#[path = "../body_residence/host.rs"]
mod host;
#[path = "../body_residence/readback.rs"]
mod readback;
#[allow(dead_code)]
#[path = "../body_residence/residence.rs"]
mod residence;
#[path = "../body_residence/source.rs"]
mod source;

pub(super) fn commit(
    root: &Path,
    manifest: &ExactVectorSnapshot,
    prior: Option<(&BoundedResourceRef, History)>,
) {
    let (boot, sequence, expected, previous) = match prior {
        None => ("boot/publish", 1, None, None),
        Some((reference, body)) => ("boot/revision", 12, Some(reference), Some(body)),
    };
    let selected = Arc::new(residence::selected(
        &root.join("snapshots"),
        boot,
        manifest.reference().clone(),
        false,
    ));
    let compiled = source::compile(Some(selected.reference()));
    let (mut host, selected) = host::initialize(&compiled, root, boot, Some(selected)).unwrap();
    let selected = selected.unwrap();
    let plan = body::plan(&compiled, host.advertisement(), Some(&selected));
    let staged = body::staged_body(
        &plan,
        previous.as_ref().map(|h| h.body.clone()),
        sequence,
        "residence",
    );
    let session = body::session(plan, Some(staged.clone()), sequence, "residence");
    let run = execution::run(
        &mut host,
        &session,
        &root.join("state"),
        Some(&selected),
        &[execution::input(manifest.json_text())],
        2,
        2,
        false,
    );
    let report = run.report.unwrap();
    assert!(!matches!(
        report.report().terminal,
        TerminalDisposition::Failed { .. }
    ));
    assert!(run.started && run.timer.started());
    run.timer.assert_no_play_allocation();
    assert_eq!(run.output.values.len(), 2);
    assert_eq!(
        run.output.values[0].bytes.as_ref(),
        execution::expected(&compiled, expected)
    );
    assert_eq!(
        run.output.values[1].bytes.as_ref(),
        execution::expected(&compiled, Some(manifest.reference()))
    );
    std::fs::write(
        root.join("body.json"),
        serde_json::to_vec(&retain(previous, staged, &session, report.report())).unwrap(),
    )
    .unwrap();
}

pub(super) fn recover(root: &Path, sequence: u64) -> (BoundedResourceRef, Vec<u8>, History) {
    let previous: History =
        serde_json::from_slice(&std::fs::read(root.join("body.json")).unwrap()).unwrap();
    let compiled = source::compile(None);
    let (mut host, _) =
        host::initialize(&compiled, root, &format!("boot/recovery/{sequence}"), None).unwrap();
    let plan = body::plan(&compiled, host.advertisement(), None);
    let staged = body::staged_body(&plan, Some(previous.body.clone()), sequence, "recovery");
    let session = body::session(plan, Some(staged.clone()), sequence, "recovery");
    let run = execution::run(
        &mut host,
        &session,
        &root.join("state"),
        None,
        &[],
        1,
        1,
        false,
    );
    let report = run.report.unwrap();
    assert!(!matches!(
        report.report().terminal,
        TerminalDisposition::Failed { .. }
    ));
    assert!(run.started && run.timer.started());
    run.timer.assert_no_play_allocation();
    assert_eq!(run.output.values.len(), 1);
    let bytes = run.output.values[0].bytes.as_ref();
    let value = StructuredInfoValue::from_canonical_bytes(bytes).unwrap();
    let StructuredInfoValueShape::Variant {
        tag: "some",
        payload,
    } = value.shape()
    else {
        panic!("missing committed Current")
    };
    let StructuredInfoValueShape::Leaf(data) = payload.shape() else {
        panic!("expected reference")
    };
    let reference = BoundedResourceRef::decode(data).unwrap();
    assert_eq!(bytes, execution::expected(&compiled, Some(&reference)));
    let retained = retain(Some(previous), staged, &session, report.report());
    let (json, mut history) = readback::read(
        root,
        retained.body.clone(),
        reference.clone(),
        sequence + 1,
        |staged, session, report| retain(Some(retained), staged, session, report),
    );
    while let Some(segment) = history.seal_oldest_terminal_wake().unwrap() {
        archive(root, &history, segment);
    }
    if let Some(segment) = history.seal_body_workload_history().unwrap() {
        archive(root, &history, segment);
    }
    history.validate().unwrap();
    (reference, json, history)
}

fn retain(
    prior: Option<History>,
    staged: Body,
    session: &BodyPlanningSession,
    report: &BodyRunReport,
) -> History {
    let mut history = prior.unwrap_or_else(|| {
        History::born(
            staged.clone(),
            BodyMembership::new(staged.body_id.clone()).unwrap(),
            "Gallery".into(),
        )
        .unwrap()
    });
    let changes: Vec<_> = staged
        .events
        .iter()
        .skip(history.body.events.len())
        .enumerate()
        .map(|(i, event)| {
            (
                event.sign_id().clone(),
                history.last_sequence() + 1 + i as u64,
            )
        })
        .collect();
    if !changes.is_empty() {
        history
            .append_body_workload_events(staged, &changes)
            .unwrap();
    }
    let wake = report
        .wake_at_start
        .lull(report.terminal_sign.sign_id.clone())
        .unwrap();
    history
        .append_wake(
            body::retained(session, report),
            wake,
            history.last_sequence() + 1,
        )
        .unwrap();
    history
}

fn archive(root: &Path, history: &History, segment: conduit_body::BodyBiographyArchiveSegment) {
    use std::io::Write;
    let path = root.join(format!("archive-{}", segment.ordinal));
    let mut file = std::fs::File::create_new(&path).unwrap();
    file.write_all(&serde_json::to_vec(&segment).unwrap())
        .unwrap();
    file.sync_all().unwrap();
    std::fs::File::open(root).unwrap().sync_all().unwrap();
    let saved: conduit_body::BodyBiographyArchiveSegment =
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    saved.validate_as_head_of(history).unwrap();
    assert_eq!(saved, segment);
}
