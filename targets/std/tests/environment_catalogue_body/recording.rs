//! Actual sealed DHT chunk -> selected JSON/State -> independent file read ->
//! actual catalogue/State -> ordinary non-IMAGE law. Acquisition, context and
//! grants remain CPU fixtures; no authentication, producer retirement or ACK.
use super::{body, catalogue, execution, fixture, host, matching, reentry, residence, source};
use conduit_body::{Body, BodyPlanningSession, BodyPlotPlan, Wake};
use conduit_core::*;
use conduit_std_host::{
    json_snapshot_file::SelectedJsonSnapshotResidence, ExternalForeInput, StdHost,
};
use std::{path::Path, sync::Arc};
#[path = "recording/chunk.rs"]
mod chunk;
#[path = "recording/source.rs"]
mod chunk_source;
#[path = "recording/history.rs"]
mod history;
#[path = "recording/recovery.rs"]
mod recovery;
use chunk::Chunk;
struct Chain {
    root: tempfile::TempDir,
    body: Body,
    chunk: Chunk,
    chunk_reference: BoundedResourceRef,
    catalogue_reference: BoundedResourceRef,
    catalogue_current: Vec<u8>,
    pending: matching::facts::Pending,
    next_sequence: u64,
    history: Option<history::History>,
}
fn selected(
    root: &Path,
    previous: Option<Body>,
    sequence: u64,
    boot: &str,
    compiled: &source::Compiled,
    reference: BoundedResourceRef,
    write: bool,
) -> (
    StdHost,
    Arc<SelectedJsonSnapshotResidence>,
    BodyPlanningSession,
    Body,
) {
    let selection = Arc::new(residence::selected_operation(
        &root.join("snapshots"),
        boot,
        reference,
        false,
        write,
    ));
    let (host, selection) = host::initialize(compiled, root, boot, Some(selection)).unwrap();
    let selection = selection.unwrap();
    let plan = body::plan(compiled, host.advertisement(), Some(&selection));
    let staged = body::staged_body(&plan, previous, sequence, "stored-recording");
    let session = BodyPlanningSession::prepare(
        &staged,
        sequence,
        format!("sign/stored-recording/{sequence}/wake").into(),
        vec![BodyPlotPlan {
            plot: conduit_body::ResidentPlot::new(
                plan.source_document_id.clone(),
                plan.checked_plot_id.clone(),
            ),
            plan,
        }],
    )
    .unwrap();
    (host, selection, session, staged)
}
fn reference_from_current(bytes: &[u8]) -> BoundedResourceRef {
    let value = StructuredInfoValue::from_canonical_bytes(bytes).unwrap();
    let StructuredInfoValueShape::Variant {
        tag: "some",
        payload,
    } = value.shape()
    else {
        panic!("actual committed reference")
    };
    let StructuredInfoValueShape::Leaf(bytes) = payload.shape() else {
        panic!("opaque reference")
    };
    BoundedResourceRef::decode(bytes).unwrap()
}
/// Passive custody of the actual preparation and terminal lifecycle witnesses.
struct Completed {
    body: Body,
    staged: Body,
    wake: Wake,
}
impl Completed {
    fn new(
        staged: Body,
        session: &BodyPlanningSession,
        report: &conduit_std_host::body_execution::BodyRunReport,
    ) -> Self {
        let wake = if matches!(report.terminal, TerminalDisposition::Failed { .. }) {
            report
                .wake_at_start
                .fail(report.terminal_sign.sign_id.clone())
        } else {
            report
                .wake_at_start
                .lull(report.terminal_sign.sign_id.clone())
        }
        .unwrap();
        Self {
            body: body::retained(session, report),
            staged,
            wake,
        }
    }
    fn record(&self, history: &mut history::History) {
        history.before_wake(self.staged.clone());
        history.after_run(self.body.clone(), self.wake.clone());
    }
}
fn publish(
    root: &Path,
    previous: Option<Body>,
    sequence: u64,
    compiled: &source::Compiled,
    reference: BoundedResourceRef,
    port: &str,
    bytes: Vec<u8>,
) -> (Completed, Vec<u8>, StateId) {
    let (mut host, selection, session, staged) = selected(
        root,
        previous,
        sequence,
        &format!("boot/stored-publication/{sequence}"),
        compiled,
        reference,
        true,
    );
    let state = body::seed_identity(&session.current_plan().plots[0].plan)
        .0
        .clone();
    let result = execution::run(
        &mut host,
        &session,
        &root.join("state"),
        Some(&selection),
        &[ExternalForeInput {
            front_port_id: port.into(),
            track: ConnectionTrack::Payload,
            bytes,
        }],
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
    assert!(report.report().cleanup_failure.is_none());
    result.timer.assert_no_play_allocation();
    assert_eq!(result.output.values.len(), 2);
    assert_eq!(
        result.output.values[0].bytes.as_ref(),
        execution::expected(compiled, None)
    );
    let current = result.output.values[1].bytes.as_ref().to_vec();
    assert_eq!(reference_from_current(&current), *selection.reference());
    (
        Completed::new(staged, &session, report.report()),
        current,
        state,
    )
}
fn readback(root: &Path, previous: Body, reference: &BoundedResourceRef) -> (Body, Vec<u8>) {
    let (body, json, _) = readback_current(root, previous, reference, 2, None);
    (body.body, json)
}
fn readback_current(
    root: &Path,
    previous: Body,
    reference: &BoundedResourceRef,
    sequence: u64,
    expected_current: Option<&BoundedResourceRef>,
) -> (Completed, Vec<u8>, Vec<u8>) {
    let compiled = source::file_readback(reference);
    let (mut host, selection, session, staged) = selected(
        root,
        Some(previous),
        sequence,
        &format!("boot/stored-independent-read/{sequence}"),
        &compiled,
        reference.clone(),
        false,
    );
    let result = execution::run(
        &mut host,
        &session,
        &root.join("state"),
        Some(&selection),
        &[ExternalForeInput {
            front_port_id: "reference".into(),
            track: ConnectionTrack::Payload,
            bytes: reference.encode().unwrap(),
        }],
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
    assert!(report.report().cleanup_failure.is_none());
    result.timer.assert_no_play_allocation();
    assert_eq!(result.output.values.len(), 2);
    let current = result
        .output
        .values
        .iter()
        .find(|v| v.front_port_id.as_str() == "current")
        .unwrap();
    // A reference Fore never updates the separate catalogue seed.
    assert_eq!(
        current.bytes.as_ref(),
        execution::expected(&compiled, expected_current)
    );
    let current = current.bytes.as_ref().to_vec();
    let json = result
        .output
        .values
        .iter()
        .find(|v| v.front_port_id.as_str() == "json")
        .unwrap()
        .bytes
        .as_ref()
        .to_vec();
    (
        Completed::new(staged, &session, report.report()),
        json,
        current,
    )
}
fn chain(independent_readback: bool) -> Chain {
    let root = fixture::directories();
    let chunk = Chunk::new(1);
    let compiled = chunk_source::chunk(&chunk.reference);
    let (previous, current, chunk_state) = publish(
        root.path(),
        None,
        1,
        &compiled,
        chunk.reference.clone(),
        "chunk",
        chunk.bytes.clone(),
    );
    let mut history =
        (!independent_readback).then(|| history::History::born(previous.staged.clone()));
    if let Some(history) = &mut history {
        previous.record(history);
    }
    let previous = previous.body;
    let chunk_reference = reference_from_current(&current);
    let (previous, bytes, catalogue_sequence) = if independent_readback {
        let (body, read) = readback(root.path(), previous, &chunk_reference);
        (body, read, 3)
    } else {
        // Occupied-slot setup needs a committed chunk and catalogue, not a
        // redundant read Play. This validates encoder bytes; only the positive
        // case claims independent stored-byte validation. Keep Body bounds.
        (previous, chunk.bytes.clone(), 2)
    };
    // Validate selected bytes/context before any catalogue publication.
    let mut validated = chunk.validate_content(&bytes);
    let catalogue = catalogue::PreparedRecordingCatalog::prepare(
        std::slice::from_ref(&chunk_reference),
        2,
        32768,
    )
    .unwrap();
    let mut catalogue_reader = catalogue::PreparedRecordingCatalogReader::default();
    catalogue_reader.read(catalogue.content()).unwrap();
    assert_eq!(catalogue_reader.len(), 1);
    assert_eq!(
        catalogue_reader.encoded_reference(0),
        Some(chunk_reference.encode().unwrap().as_slice())
    );
    let mut catalogue_reference = fixture::chunk(99);
    catalogue_reference.extent.bytes = catalogue.content().len() as u64;
    let compiled = source::compile(Some(&catalogue_reference));
    let (body, catalogue_current, catalogue_state) = publish(
        root.path(),
        Some(previous),
        catalogue_sequence,
        &compiled,
        catalogue_reference.clone(),
        "catalog",
        catalogue.content().as_bytes().to_vec(),
    );
    if let Some(history) = &mut history {
        body.record(history);
    }
    let body = body.body;
    assert_ne!(
        chunk_state, catalogue_state,
        "chunk Ref never enters catalogue seed"
    );
    let catalogue_reference = reference_from_current(&catalogue_current);
    let pending = chunk.pending(
        &mut validated,
        chunk_reference.clone(),
        catalogue_reference.clone(),
    );
    Chain {
        root,
        body,
        chunk,
        chunk_reference,
        catalogue_reference,
        catalogue_current,
        pending,
        next_sequence: catalogue_sequence + 1,
        history,
    }
}
#[test]
fn actual_stored_chunk_readback_and_catalogue_current_reach_authored_law_in_same_body() {
    let chain = chain(true);
    let law = matching::law::compile();
    assert_eq!(
        (
            chain.pending.first,
            chain.pending.last,
            chain.pending.samples
        ),
        (7, 10, 3)
    );
    assert_eq!(chain.pending.chunk, chain.chunk_reference);
    let candidate =
        matching::law::candidate(&law.program, &chain.pending, &chain.catalogue_current);
    let expected_body = chain.body.body_id.clone();
    let (retained, matched) = matching::play::run(&law, chain.body, chain.next_sequence, candidate);
    assert_eq!(
        matched,
        matching::facts::expected(&law.program, Some(&chain.pending))
    );
    // Root retains the original file directories throughout every Play.
    assert!(!residence::images(chain.root.path()).is_empty());
    assert_eq!(retained.body_id, expected_body);
}
#[test]
fn occupied_new_chunk_has_no_new_committed_witness_and_preserves_catalogue_seed() {
    let chain = chain(false);
    let before = residence::images(chain.root.path());
    let candidate = Chunk::new(2);
    assert_ne!(candidate.bytes, chain.chunk.bytes);
    assert_eq!(candidate.bytes.len(), chain.chunk.bytes.len());
    // A distinct valid chunk attempts the already occupied immutable slot. No
    // handwritten service completion, observer or replacement Ref is supplied.
    let compiled = chunk_source::chunk(&chain.chunk_reference);
    let (mut host, selection, session, _) = selected(
        chain.root.path(),
        Some(chain.body),
        chain.next_sequence,
        "boot/stored-occupied",
        &compiled,
        chain.chunk_reference.clone(),
        true,
    );
    let result = execution::run(
        &mut host,
        &session,
        &chain.root.path().join("state"),
        Some(&selection),
        &[ExternalForeInput {
            front_port_id: "chunk".into(),
            track: ConnectionTrack::Payload,
            bytes: candidate.bytes,
        }],
        2,
        2,
        false,
    );
    let report = result.report.unwrap();
    assert!(
        matches!(report.report().terminal, TerminalDisposition::Failed { .. }),
        "{:?}",
        report.report()
    );
    let failure = report.report().kernel_failure.unwrap();
    assert_eq!(failure.code, conduit_kernel::FailureCode::HostCallFailed);
    assert_eq!(failure.detail, 18, "occupied immutable publication");
    result.timer.assert_no_play_allocation();
    // Failure can cancel the Play before its initial Current is delivered.
    // Any delivered Current must be the old value, never a new commit event.
    assert!(result.output.values.len() <= 1);
    for value in &result.output.values {
        assert_eq!(reference_from_current(&value.bytes), chain.chunk_reference);
    }
    let after = residence::images(chain.root.path());
    for (path, bytes) in &before {
        assert_eq!(after.get(path), Some(bytes), "committed {path:?}");
    }
    // The protocol may leave an unselected staging candidate; do not hide it.
    let previous = body::retained(&session, report.report());
    let (_, recovered) = reentry::recover(
        chain.root.path(),
        previous,
        Some(&chain.catalogue_reference),
        "boot/catalogue-after-occupied-chunk",
        chain.next_sequence + 1,
    );
    assert_eq!(recovered, Some(chain.catalogue_reference));
}
