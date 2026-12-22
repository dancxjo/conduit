//! Synthetic records only. Exercise actual immutable publication and Boot replacement.
use super::*;
use crate::hosted_vector_search::{
    snapshot::{ExactVectorSnapshot, SnapshotRefusal},
    HostedVectorSearchTerminal,
};
use crate::json_snapshot_file::SelectedJsonSnapshotResidence;
use conduit_core::{BoundedResourceRef, PlannedGear};
use std::path::Path;
#[path = "../../tests/common/snapshot_selection.rs"]
mod selection;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn storage(
    root: &Path,
    boot: &str,
    write: bool,
    reference: &BoundedResourceRef,
) -> (SelectedJsonSnapshotResidence, PlannedGear) {
    let max = conduit_std_offers::JSON_SNAPSHOT_MAXIMUM_BYTES;
    (
        selection::selection(root, boot, write, reference.clone(), max),
        selection::binding(boot, write, reference.clone(), max).0,
    )
}

fn grant() -> VectorIndexAuthorization {
    VectorIndexAuthorization {
        authority_identity: "authority/fresh-query".into(),
        authority: VectorIndexAuthority {
            query: true,
            insert: false,
            upsert: false,
            delete: false,
            maintain: false,
        },
    }
}

fn publish(
    root: &Path,
    contract: &VectorIndexContract,
    records: &[ExactVectorSearchCandidate<String>],
) -> BoundedResourceRef {
    let snapshot = ExactVectorSnapshot::prepare(contract, records).unwrap();
    let (selected, write) = storage(root, "boot/write", true, snapshot.reference());
    snapshot.publish(&selected, &write).unwrap();
    snapshot.reference().clone()
}

fn search(
    root: &Path,
    contract: VectorIndexContract,
    reference: &BoundedResourceRef,
    boot: &str,
) -> VectorSearchValue<String> {
    search_expected(root, contract, reference, boot, &candidates())
}

fn search_expected(
    root: &Path,
    contract: VectorIndexContract,
    reference: &BoundedResourceRef,
    boot: &str,
    expected: &[ExactVectorSearchCandidate<String>],
) -> VectorSearchValue<String> {
    let (selected, read) = storage(root, boot, false, reference);
    let reopen = || {
        ExactVectorSearchAdapter::reopen_snapshot(
            "process/recovered",
            contract.clone(),
            grant(),
            &selected,
            &read,
        )
        .unwrap()
    };
    let mut installed = host(Box::new(reopen()), boot);
    let planned = plan(&installed);
    let placement = planned.fragments[0]
        .placements
        .iter()
        .find(|p| p.kind_id.as_str() == conduit_ai::VECTOR_SEARCH_KIND)
        .unwrap();
    let query = serde_json::to_vec(&conduit_ai::SimilarityQuery {
        embedding: Embedding::from_values(profile(), vec![1.0, 0.0, 0.0]).unwrap(),
        metric: SimilarityMetric::CosineSimilarity,
        top_k: 2,
        threshold: None,
        filters: conduit_ai::MetadataFilters::from_values(Vec::new()).unwrap(),
        temporal_intent: None,
    })
    .unwrap();
    let mut output = Vec::new();
    assert_eq!(
        reopen().execute(placement, &query, &mut output),
        HostedVectorSearchTerminal::Produced
    );
    let mut timer = RecordingTimer { waits: Vec::new() };
    let report = installed
        .run_fragment_to(planned.fragments[0].clone(), &mut Vec::new(), &mut timer)
        .unwrap();
    assert!(matches!(
        report.observations.last().map(|item| &item.kind),
        Some(conduit_core::ObservationKind::PlanTerminal {
            disposition: TerminalDisposition::Completed
        })
    ));
    let result: VectorSearchValue<String> = serde_json::from_slice(&output).unwrap();
    let (source, fetch) = storage(root, "boot/source", false, reference);
    for hit in &result.hits {
        let record =
            ExactVectorSnapshot::fetch_source(&contract, reference, hit, &source, &fetch).unwrap();
        assert_eq!(
            record,
            expected
                .iter()
                .find(|c| c.record.source_identity == hit.source_identity)
                .unwrap()
                .record
        );
    }
    result
}

#[test]
fn new_boot_recovers_selected_hits_and_old_generation_cannot_restore_removed_record() {
    // The child receives only the public reference. No records, prepared
    // adapter, state, handles or grants survive the process boundary.
    const CHILD: &str = "CONDUIT_TEST_VECTOR_SNAPSHOT_REFERENCE";
    let mut contract = state().contract;
    if let Ok(encoded) = std::env::var(CHILD) {
        let bytes: Vec<u8> = serde_json::from_str(&encoded).unwrap();
        let reference = BoundedResourceRef::decode(&bytes).unwrap();
        let result = search(Path::new("."), contract.clone(), &reference, "reopened");
        assert_eq!(result.index_generation, contract.generation);
        assert_eq!(result.hits[0].value, "value/alpha");
        assert_eq!(result.hits[0].source_identity, "source/alpha");
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let original = publish(root.path(), &contract, &candidates());
    let result = search(root.path(), contract.clone(), &original, "first");
    assert_eq!(result.hits[0].source_identity, "source/alpha");
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            std::thread::current().name().unwrap(),
            "--test-threads=1",
        ])
        .current_dir(root.path())
        .env(
            CHILD,
            serde_json::to_string(&original.encode().unwrap()).unwrap(),
        )
        .output()
        .unwrap();
    assert!(
        child.status.success()
            && String::from_utf8_lossy(&child.stdout).contains("1 passed; 0 failed"),
        "child output: {} {}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
    contract.generation += 1;
    let replacement = publish(root.path(), &contract, &candidates()[1..]);
    let result = search(root.path(), contract.clone(), &replacement, "replacement");
    assert_eq!(result.hits[0].value, "value/beta");
    assert_eq!(result.candidate_count, 2);
    let (old, read) = storage(root.path(), "fresh", false, &original);
    assert!(matches!(
        ExactVectorSearchAdapter::reopen_snapshot(
            "process/recovered",
            contract,
            grant(),
            &old,
            &read
        ),
        Err(SnapshotRefusal::WrongGeneration)
    ));
}

#[test]
fn index_and_storage_authority_are_independent_and_snapshots_are_bounded() {
    let root = tempfile::tempdir().unwrap();
    let contract = state().contract;
    let reference = publish(root.path(), &contract, &candidates());
    let (selected, read) = storage(root.path(), "reader", false, &reference);
    let mut denied = grant();
    denied.authority.query = false;
    assert!(matches!(
        ExactVectorSearchAdapter::reopen_snapshot(
            "process/test",
            contract.clone(),
            denied,
            &selected,
            &read
        ),
        Err(SnapshotRefusal::Resource(
            conduit_ai::VectorIndexResourceRefusal::QueryNotAuthorized
        ))
    ));
    let (_, stale) = storage(root.path(), "older", false, &reference);
    assert!(matches!(
        ExactVectorSearchAdapter::reopen_snapshot(
            "process/test",
            contract.clone(),
            grant(),
            &selected,
            &stale
        ),
        Err(SnapshotRefusal::Storage(_))
    ));
    let mut records = candidates();
    records[0].record.value = "x".repeat(4097);
    assert!(matches!(
        ExactVectorSnapshot::prepare(&contract, &records),
        Err(SnapshotRefusal::Capacity)
    ));
    records[0] = records[1].clone();
    assert!(matches!(
        ExactVectorSnapshot::prepare(&contract, &records),
        Err(SnapshotRefusal::Resource(
            conduit_ai::VectorIndexResourceRefusal::SourceAlreadyPresent
        ))
    ));
}

#[test]
fn a_valid_json_file_with_the_expected_size_cannot_substitute_for_the_corpus() {
    let root = tempfile::tempdir().unwrap();
    let contract = state().contract;
    let snapshot = ExactVectorSnapshot::prepare(&contract, &candidates()).unwrap();
    let reference = snapshot.reference();
    let (selected, placement) = storage(root.path(), "writer", true, reference);
    let mut unrelated = vec![b' '; reference.extent.bytes as usize];
    unrelated[0] = b'0';
    selected
        .prepare_operation(&placement)
        .unwrap()
        .publish(&placement.authority[0], &unrelated)
        .unwrap();
    assert!(matches!(
        snapshot.reconcile_publication(&selected, &placement),
        Err(SnapshotRefusal::Storage(
            crate::json_snapshot_file::JsonSnapshotFileRefusal::File(
                conduit_linux_snapshot_store::FileSnapshotRefusal::StagedRecordMismatch
            )
        ))
    ));
    let (selected, placement) = storage(root.path(), "reader", false, reference);
    assert!(matches!(
        ExactVectorSearchAdapter::reopen_snapshot(
            "process/test",
            contract,
            grant(),
            &selected,
            &placement
        ),
        Err(SnapshotRefusal::WrongContent)
    ));
}

#[test]
fn an_empty_replacement_still_pins_the_encoder_profile() {
    let root = tempfile::tempdir().unwrap();
    let mut contract = state().contract;
    let reference = publish(root.path(), &contract, &[]);
    let (selected, placement) = storage(root.path(), "reader", false, &reference);
    contract.embedding_profile.provider_identity = "other/provider".into();
    assert!(matches!(
        ExactVectorSearchAdapter::reopen_snapshot(
            "process/test",
            contract,
            grant(),
            &selected,
            &placement
        ),
        Err(SnapshotRefusal::Resource(
            conduit_ai::VectorIndexResourceRefusal::InvalidEmbeddingProfile
        ))
    ));
}

#[test]
fn fetching_a_hit_requires_the_searched_version_and_a_current_read() {
    let root = tempfile::tempdir().unwrap();
    let contract = state().contract;
    let reference = publish(root.path(), &contract, &candidates());
    let result = search(root.path(), contract.clone(), &reference, "search");
    let hit = &result.hits[0];
    let (selected, read) = storage(root.path(), "fetch", false, &reference);
    let (_, old) = storage(root.path(), "old", false, &reference);
    let fetch = |h, p| ExactVectorSnapshot::fetch_source(&contract, &reference, h, &selected, p);
    assert!(matches!(fetch(hit, &old), Err(SnapshotRefusal::Storage(_))));
    let mut changed = hit.clone();
    changed.resource_identity = result.hits[1].resource_identity.clone();
    assert!(matches!(
        fetch(&changed, &read),
        Err(SnapshotRefusal::SourceMismatch)
    ));
    let mut stale_hit = hit.clone();
    stale_hit.index_generation += 1;
    assert!(matches!(
        fetch(&stale_hit, &read),
        Err(SnapshotRefusal::WrongGeneration)
    ));
    let different = ExactVectorSnapshot::prepare(&contract, &candidates()[..2]).unwrap();
    assert!(matches!(
        ExactVectorSnapshot::fetch_source(&contract, different.reference(), hit, &selected, &read),
        Err(SnapshotRefusal::WrongContent)
    ));
}

#[test]
fn owner_recovery_finishes_an_exact_private_generation_without_reissuing_a_write() {
    use crate::json_snapshot_file::JsonSnapshotFileRefusal::File;
    use conduit_linux_snapshot_store::FileSnapshotRefusal as F;
    use std::{fs, os::unix::fs::MetadataExt};

    let root = tempfile::tempdir().unwrap();
    let contract = state().contract;
    let snapshot = ExactVectorSnapshot::prepare(&contract, &candidates()).unwrap();
    let reference = snapshot.reference();
    let (selected, write) = storage(root.path(), "recovery", true, reference);
    let recover = || snapshot.reconcile_publication(&selected, &write);
    assert!(matches!(
        recover(),
        Err(SnapshotRefusal::Storage(File(F::Missing)))
    ));
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);

    let (original, old) = storage(root.path(), "original", true, reference);
    snapshot.publish(&original, &old).unwrap();
    // Recreate the store's private-only crash state using the real record.
    let entry = fs::read_dir(root.path()).unwrap().next().unwrap().unwrap();
    let inode = entry.metadata().unwrap().ino();
    let pending = root
        .path()
        .join(format!(".pending-{}", entry.file_name().to_str().unwrap()));
    fs::rename(entry.path(), &pending).unwrap();
    assert!(snapshot.reconcile_publication(&selected, &old).is_err());
    assert!(pending.exists());
    assert!(!entry.path().exists());
    recover().unwrap();
    assert!(!pending.exists());
    recover().unwrap();
    assert_eq!(entry.path().metadata().unwrap().ino(), inode);
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    assert_eq!(
        search(root.path(), contract, reference, "recovered").hits[0].value,
        "value/alpha"
    );
}

#[path = "vector_revision_tests.rs"]
mod revision;

#[path = "vector_page_tests.rs"]
mod pages;
