//! Actual sealed DHT chunk -> selected JSON/State -> independent file read ->
//! actual catalogue/State -> ordinary non-IMAGE law. Acquisition, context and
//! grants remain CPU fixtures; no authentication, producer retirement or ACK.
use super::{body, catalogue, execution, fixture, host, matching, reentry, residence, source};
use conduit_body::{Body, BodyPlanningSession};
use conduit_core::*;
use conduit_std_host::{
    json_snapshot_file::SelectedJsonSnapshotResidence, ExternalForeInput, StdHost,
};
use std::{path::Path, sync::Arc};
#[path = "recording/chunk.rs"]
mod chunk;
#[path = "recording/source.rs"]
mod chunk_source;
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
    let session = body::session(
        body::plan(compiled, host.advertisement(), Some(&selection)),
        previous,
        sequence,
        "stored-recording",
    );
    (host, selection, session)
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
fn publish(
    root: &Path,
    previous: Option<Body>,
    sequence: u64,
    compiled: &source::Compiled,
    reference: BoundedResourceRef,
    port: &str,
    bytes: Vec<u8>,
) -> (Body, Vec<u8>, StateId) {
    let (mut host, selection, session) = selected(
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
    (body::retained(&session, report.report()), current, state)
}
fn readback(root: &Path, previous: Body, reference: &BoundedResourceRef) -> (Body, Vec<u8>) {
    let compiled = source::file_readback(reference);
    let (mut host, selection, session) = selected(
        root,
        Some(previous),
        2,
        "boot/stored-independent-read",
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
    // Reading the chunk never updates the separate catalogue seed.
    assert_eq!(current.bytes.as_ref(), execution::expected(&compiled, None));
    let json = result
        .output
        .values
        .iter()
        .find(|v| v.front_port_id.as_str() == "json")
        .unwrap()
        .bytes
        .as_ref()
        .to_vec();
    (body::retained(&session, report.report()), json)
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
    let (mut host, selection, session) = selected(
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
