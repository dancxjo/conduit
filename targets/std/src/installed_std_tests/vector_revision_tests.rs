//! Real temporary files, synthetic records, independent selections per Boot.
use super::*;
use crate::hosted_vector_search::snapshot::{ExactVectorChange as Change, PreparedVectorRevision};
use conduit_ai::{VectorIndexHandle, VectorIndexResourceRefusal as R};

fn editor(contract: &VectorIndexContract) -> (VectorIndexAuthorization, VectorIndexHandle) {
    let permission = VectorIndexAuthorization {
        authority_identity: "authority/edit".into(),
        authority: VectorIndexAuthority {
            insert: true,
            upsert: true,
            delete: true,
            query: false,
            maintain: false,
        },
    };
    let handle = VectorIndexState::new(contract.clone(), vec![permission.clone()])
        .unwrap()
        .handle(&permission.authority_identity)
        .unwrap();
    (permission, handle)
}

#[test]
fn selected_revision_survives_reopen_and_reconciles_only_its_exact_publication() {
    let root = tempfile::tempdir().unwrap();
    let mut contract = state().contract;
    let mut records = candidates();
    let alpha = records.remove(0);
    let mut corrected = alpha.clone();
    corrected.record.value = "value/corrected".into();
    let mut current = publish(root.path(), &contract, &records);
    let (_, stale) = editor(&contract);
    for (operation, change, first) in [
        ("insert", Change::Insert(&alpha), "value/alpha"),
        ("correct", Change::Upsert(&corrected), "value/corrected"),
        ("delete", Change::Delete("source/alpha"), "value/beta"),
    ] {
        let (selected, read) = storage(root.path(), "reader", false, &current);
        let (permission, handle) = editor(&contract);
        let prepare = |auth, handle: &VectorIndexHandle, change| {
            PreparedVectorRevision::prepare(
                &contract,
                &current,
                &selected,
                &read,
                auth,
                handle,
                format!("mutation/{operation}"),
                change,
            )
        };
        if operation != "insert" {
            assert!(matches!(
                prepare(permission.clone(), &stale, Change::Delete("source/alpha")),
                Err(SnapshotRefusal::Resource(R::StaleGeneration))
            ));
        }
        let revision = prepare(permission, &handle, change).unwrap();
        let (writer, write) = storage(root.path(), "writer", true, revision.reference());
        assert!(revision.publish(&writer, &read).is_err());
        let receipt = revision.publish(&writer, &write).unwrap();
        assert_eq!(receipt.predecessor, current);
        assert_eq!(receipt.mutation.prior_generation, contract.generation);
        assert_eq!(receipt.mutation.generation, contract.generation + 1);
        assert!(revision.publish(&writer, &write).is_err());
        let (fresh, recover) = storage(root.path(), "reconcile", true, revision.reference());
        assert_eq!(
            revision.reconcile_publication(&fresh, &recover).unwrap(),
            receipt
        );
        match operation {
            "insert" => records.push(alpha.clone()),
            "correct" => *records.last_mut().unwrap() = corrected.clone(),
            _ => {
                records.pop().unwrap();
            }
        }
        assert_eq!(receipt.mutation.item_count as usize, records.len());
        contract.generation = receipt.mutation.generation;
        current = receipt.successor;
        let result = search_expected(root.path(), contract.clone(), &current, operation, &records);
        assert_eq!(result.hits[0].value, first);
        if operation == "delete" {
            assert!(result
                .hits
                .iter()
                .all(|hit| hit.source_identity != "source/alpha"));
        }
    }
}

#[test]
fn mutation_denials_and_overflow_leave_only_the_original_generation() {
    let root = tempfile::tempdir().unwrap();
    let contract = state().contract;
    let records = candidates();
    let current = publish(root.path(), &contract, &records);
    let (reader, read) = storage(root.path(), "reader", false, &current);
    let (permission, handle) = editor(&contract);
    let prepare = |auth, change| {
        PreparedVectorRevision::prepare(
            &contract,
            &current,
            &reader,
            &read,
            auth,
            &handle,
            "mutation/test".into(),
            change,
        )
    };
    // A sibling version at the same generation must not pass the owner fence.
    let sibling = ExactVectorSnapshot::prepare(&contract, &records[1..]).unwrap();
    assert!(matches!(
        PreparedVectorRevision::prepare(
            &contract,
            sibling.reference(),
            &reader,
            &read,
            permission.clone(),
            &handle,
            "mutation/wrong-base".into(),
            Change::Delete("source/alpha")
        ),
        Err(SnapshotRefusal::WrongContent)
    ));
    let mut denied = permission.clone();
    denied.authority.insert = false;
    denied.authority.upsert = false;
    assert!(matches!(
        prepare(denied.clone(), Change::Insert(&records[0])),
        Err(SnapshotRefusal::Resource(R::InsertNotAuthorized))
    ));
    assert!(matches!(
        prepare(denied.clone(), Change::Upsert(&records[0])),
        Err(SnapshotRefusal::Resource(R::UpsertNotAuthorized))
    ));
    denied.authority.delete = false;
    assert!(matches!(
        prepare(denied, Change::Delete("source/alpha")),
        Err(SnapshotRefusal::Resource(R::DeleteNotAuthorized))
    ));
    assert!(matches!(
        prepare(permission.clone(), Change::Insert(&records[0])),
        Err(SnapshotRefusal::Resource(R::SourceAlreadyPresent))
    ));
    let mut huge = records[0].clone();
    huge.record.value = "x".repeat(4096);
    assert!(matches!(
        prepare(permission, Change::Upsert(&huge)),
        Err(SnapshotRefusal::Capacity)
    ));
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
    assert_eq!(
        search(root.path(), contract, &current, "original").hits[0].value,
        "value/alpha"
    );
}

#[test]
fn dense_256_component_record_reopens_under_a_new_query_grant() {
    let root = tempfile::tempdir().unwrap();
    let mut contract = state().contract;
    contract.embedding_profile.dimensions = 256;
    let mut candidate = candidates().remove(0);
    // Exactly unit norm and exactly representable. This tests the dimension,
    // not arbitrary weight encodings or a multi-participant gallery.
    candidate.record.embedding =
        Embedding::from_values(contract.embedding_profile.clone(), vec![0.0625; 256]).unwrap();
    let empty = publish(root.path(), &contract, &[]);
    let (reader, read) = storage(root.path(), "reader", false, &empty);
    let (auth, handle) = editor(&contract);
    let revision = PreparedVectorRevision::prepare(
        &contract,
        &empty,
        &reader,
        &read,
        auth,
        &handle,
        "mutation/dense".into(),
        Change::Insert(&candidate),
    )
    .unwrap();
    let (writer, write) = storage(root.path(), "writer", true, revision.reference());
    let receipt = revision.publish(&writer, &write).unwrap();
    contract.generation = receipt.mutation.generation;

    let (selected, placement) = storage(root.path(), "replacement", false, &receipt.successor);
    let reopen = || {
        ExactVectorSearchAdapter::reopen_snapshot(
            "process/dense",
            contract.clone(),
            grant(),
            &selected,
            &placement,
        )
        .unwrap()
    };
    let installed = host(Box::new(reopen()), "replacement");
    let planned = plan(&installed);
    let search = planned.fragments[0]
        .placements
        .iter()
        .find(|p| p.kind_id.as_str() == conduit_ai::VECTOR_SEARCH_KIND)
        .unwrap();
    let query = serde_json::to_vec(&conduit_ai::SimilarityQuery {
        embedding: candidate.record.embedding.clone(),
        metric: SimilarityMetric::CosineSimilarity,
        top_k: 1,
        threshold: None,
        filters: conduit_ai::MetadataFilters::from_values(vec![]).unwrap(),
        temporal_intent: None,
    })
    .unwrap();
    let mut output = Vec::new();
    assert_eq!(
        reopen().execute(search, &query, &mut output),
        HostedVectorSearchTerminal::Produced
    );
    let result: VectorSearchValue<String> = serde_json::from_slice(&output).unwrap();
    assert_eq!(result.hits.len(), 1);
    let hit = &result.hits[0];
    assert_eq!(hit.score.value(), 1.0);
    assert_eq!(
        ExactVectorSnapshot::fetch_source(
            &contract,
            &receipt.successor,
            hit,
            &selected,
            &placement
        )
        .unwrap(),
        candidate.record
    );
}
