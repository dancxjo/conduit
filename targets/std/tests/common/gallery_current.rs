//! Use the existing selected IMAGE residence Plot to keep only the current
//! manifest reference. The fixture carries the Body across process loss.
use conduit_core::*;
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
    prior: Option<(&BoundedResourceRef, conduit_body::Body)>,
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
    let session = body::session(plan, previous, sequence, "residence");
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
        serde_json::to_vec(&body::retained(&session, report.report())).unwrap(),
    )
    .unwrap();
}

pub(super) fn recover(
    root: &Path,
    sequence: u64,
) -> (BoundedResourceRef, Vec<u8>, conduit_body::Body) {
    let previous = serde_json::from_slice(&std::fs::read(root.join("body.json")).unwrap()).unwrap();
    let compiled = source::compile(None);
    let (mut host, _) =
        host::initialize(&compiled, root, &format!("boot/recovery/{sequence}"), None).unwrap();
    let plan = body::plan(&compiled, host.advertisement(), None);
    let session = body::session(plan, Some(previous), sequence, "recovery");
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
    let retained = body::retained(&session, report.report());
    let (json, body) = readback::read(root, retained, reference.clone(), sequence + 1);
    (reference, json, body)
}
