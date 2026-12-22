//! A loss notification must belong to the same admitted index snapshot.
use super::*;

#[test]
fn retired_provider_cannot_invalidate_a_rebuilt_index_with_a_fresh_handle() {
    let metric = SimilarityMetric::CosineSimilarity;
    let (mut state, mut retired, mut records) = build(metric);
    records.pop();
    let maintainer = state.handle("authority/maintain").unwrap();
    let mut replacement = HostedHnswVectorIndex::rebuild(
        &mut state,
        &maintainer,
        "maintenance/replacement".into(),
        provider("process/replacement"),
        profile(metric),
        records,
    )
    .unwrap();
    let fresh = state.handle("authority/query").unwrap();
    let before = state.clone();
    assert_eq!(
        retired.mark_provider_lost(&mut state, &fresh),
        Err(HostedHnswRefusal::StaleBackendGeneration)
    );
    assert_eq!(state, before);
    let work = hosted_query_work(63, 3).unwrap();
    let result = replacement
        .query(
            &state,
            &fresh,
            &query(metric, 8),
            admission(work, 8),
            &binding(work),
        )
        .unwrap();
    assert_eq!(result.index_generation, fresh.generation);
    assert!(!result.hits.is_empty());
}

#[test]
fn equal_generation_and_names_do_not_admit_changed_storage_extents() {
    let metric = SimilarityMetric::CosineSimilarity;
    let (_, mut backend, mut records) = build(metric);
    records[0].stored_bytes += 1;
    records[1].stored_bytes -= 1;
    let mut other = state();
    let maintainer = other.handle("authority/maintain").unwrap();
    HostedHnswVectorIndex::rebuild(
        &mut other,
        &maintainer,
        "maintenance/alternate".into(),
        provider("process/alternate"),
        profile(metric),
        records,
    )
    .unwrap();
    let handle = other.handle("authority/query").unwrap();
    assert_eq!(backend.generation(), handle.generation);
    let work = hosted_query_work(64, 3).unwrap();
    assert_eq!(
        backend.query(
            &other,
            &handle,
            &query(metric, 8),
            admission(work, 8),
            &binding(work)
        ),
        Err(HostedHnswRefusal::IndexMembershipMismatch)
    );
    let before = other.clone();
    assert_eq!(
        backend.mark_provider_lost(&mut other, &handle),
        Err(HostedHnswRefusal::IndexMembershipMismatch)
    );
    assert_eq!(other, before);
    assert!(
        conduit_std_host::hosted_vector_search::HnswVectorSearchAdapter::new(
            other, handle, backend
        )
        .is_err()
    );
}

#[test]
fn unknown_handle_cannot_retire_the_live_backend_or_bind_an_adapter() {
    let (mut state, mut backend, _) = build(SimilarityMetric::DotProductSimilarity);
    let mut forged = state.handle("authority/query").unwrap();
    forged.authority_identity = "authority/unknown".into();
    let before = state.clone();
    assert_eq!(
        backend.mark_provider_lost(&mut state, &forged),
        Err(HostedHnswRefusal::Resource(
            VectorIndexResourceRefusal::UnknownAuthority
        ))
    );
    assert_eq!(state, before);
    let work = hosted_query_work(64, 3).unwrap();
    let handle = state.handle("authority/query").unwrap();
    backend
        .query(
            &state,
            &handle,
            &query(SimilarityMetric::DotProductSimilarity, 8),
            admission(work, 8),
            &binding(work),
        )
        .unwrap();
    assert!(
        conduit_std_host::hosted_vector_search::HnswVectorSearchAdapter::new(
            state, forged, backend
        )
        .is_err()
    );
}

#[test]
fn matching_generation_cannot_rebind_a_provider_to_another_pool_or_budget() {
    let metric = SimilarityMetric::CosineSimilarity;
    let (original, mut backend, _) = build(metric);
    let handle = original.handle("authority/query").unwrap();
    let work = hosted_query_work(64, 3).unwrap();
    let mut moved = original.clone();
    moved.contract.pool_id = ResourcePoolId::from("pool/other");
    let mut resized = original.clone();
    resized.contract.bounds.maximum_storage_bytes -= 1;
    for mut state in [moved, resized] {
        let mut grant = binding(work);
        grant.pool_id = state.contract.pool_id.clone();
        assert_eq!(
            backend.query(
                &state,
                &handle,
                &query(metric, 8),
                admission(work, 8),
                &grant
            ),
            Err(HostedHnswRefusal::IndexContractMismatch)
        );
        let before = state.clone();
        assert_eq!(
            backend.mark_provider_lost(&mut state, &handle),
            Err(HostedHnswRefusal::IndexContractMismatch)
        );
        assert_eq!(state, before);
    }
    backend
        .query(
            &original,
            &handle,
            &query(metric, 8),
            admission(work, 8),
            &binding(work),
        )
        .unwrap();
}
