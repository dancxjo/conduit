use conduit_ai::{
    canonical_hit_order, ClockBasis, CompatibleMetrics, Embedding, EmbeddingNormalization,
    EmbeddingProfile, MetadataFilter, SimilarityHit, SimilarityMetric, SimilarityQuery,
    SimilarityScore, SimilarityThreshold, TemporalProvenance, TemporalRetrievalIntent,
    VectorMetadata, VectorRecord, VectorRefusal, MAXIMUM_SIMILARITY_TOP_K,
};
use conduit_plot::rust_binding::NativeRustBinding;

fn profile(normalization: EmbeddingNormalization) -> EmbeddingProfile {
    EmbeddingProfile {
        identity: "embedding/profile-1".into(),
        semantic_space_identity: "space/document-meaning-v1".into(),
        model_identity: "model/fixture-3d-v1".into(),
        provider_identity: "provider/reviewed-fixture-v1".into(),
        dimensions: 3,
        normalization,
        compatible_metrics: CompatibleMetrics::new(true, true, true).unwrap(),
    }
}

fn embedding(values: [f32; 3]) -> Embedding {
    Embedding::from_values(
        profile(EmbeddingNormalization::None),
        values.into_iter().collect(),
    )
    .unwrap()
}

fn query(metric: SimilarityMetric) -> SimilarityQuery {
    SimilarityQuery {
        embedding: embedding([1.0, 2.0, 2.0]),
        metric,
        top_k: 4,
        threshold: None,
        filters: conduit_ai::MetadataFilters::from_values(vec![MetadataFilter::equal(
            "language".into(),
            "en".into(),
        )
        .unwrap()])
        .unwrap(),
        temporal_intent: Some(TemporalRetrievalIntent::LatestEvidence),
    }
}

fn provenance() -> TemporalProvenance {
    TemporalProvenance {
        event_at: Some(100),
        valid_from: Some(100),
        valid_until: None,
        observed_at: Some(110),
        recorded_at: Some(120),
        ingested_at: Some(130),
        retrieved_at: 140,
        reference_at: 150,
        clock_basis: ClockBasis::UnixEpochMilliseconds,
        uncertainty_millis: None,
    }
}

#[test]
fn exact_cosine_dot_and_squared_l2_semantics_are_distinct() {
    let candidate = embedding([2.0, 0.0, 1.0]);
    assert_eq!(
        query(SimilarityMetric::DotProductSimilarity).score(&candidate),
        Ok(SimilarityScore::from_similarity(4.0).unwrap())
    );
    assert_eq!(
        query(SimilarityMetric::SquaredEuclideanDistance).score(&candidate),
        Ok(SimilarityScore::from_squared_distance(6.0).unwrap())
    );
    let SimilarityScore::Similarity(cosine) = query(SimilarityMetric::CosineSimilarity)
        .score(&candidate)
        .unwrap()
    else {
        panic!("cosine has similarity semantics")
    };
    assert!((cosine.get().value() - 4.0 / (9.0_f32 * 5.0).sqrt()).abs() < 0.000_001);
}

#[test]
fn same_dimensions_do_not_make_spaces_models_or_providers_compatible() {
    let base = profile(EmbeddingNormalization::None);
    for (changed, expected) in [
        (base.clone(), VectorRefusal::SemanticSpaceMismatch),
        (base.clone(), VectorRefusal::ModelMismatch),
        (base.clone(), VectorRefusal::ProviderMismatch),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, pair)| {
        let (mut changed, refusal) = pair;
        match index {
            0 => changed.semantic_space_identity = "space/other".into(),
            1 => changed.model_identity = "model/other".into(),
            _ => changed.provider_identity = "provider/other".into(),
        }
        (changed, refusal)
    }) {
        assert_eq!(
            base.compatibility(&changed, SimilarityMetric::CosineSimilarity),
            Err(expected)
        );
    }
}

#[test]
fn dimensions_and_metric_admission_are_exact_profile_compatibility() {
    let base = profile(EmbeddingNormalization::None);
    let mut dimensions = base.clone();
    dimensions.dimensions = 4;
    assert_eq!(
        base.compatibility(&dimensions, SimilarityMetric::CosineSimilarity),
        Err(VectorRefusal::DimensionMismatch)
    );

    let mut metrics = base.clone();
    metrics.compatible_metrics = CompatibleMetrics::new(false, true, true).unwrap();
    assert_eq!(
        base.compatibility(&metrics, SimilarityMetric::CosineSimilarity),
        Err(VectorRefusal::MetricNotCompatible)
    );

    metrics.compatible_metrics = CompatibleMetrics::new(false, false, false).unwrap();
    assert_eq!(metrics.validate(), Err(VectorRefusal::NoCompatibleMetric));
}

#[test]
fn normalization_and_zero_vector_laws_fail_closed() {
    let unit = Embedding::from_values(
        profile(EmbeddingNormalization::UnitLength),
        vec![1.0, 1.0, 0.0],
    )
    .unwrap_err();
    assert_eq!(unit, VectorRefusal::NormalizationMismatch);
    assert_eq!(
        query(SimilarityMetric::CosineSimilarity).score(&embedding([0.0, 0.0, 0.0])),
        Err(VectorRefusal::ZeroVector)
    );
}

#[test]
fn top_k_threshold_filters_and_temporal_intent_are_finite_and_typed() {
    let mut bounded = query(SimilarityMetric::DotProductSimilarity);
    bounded.top_k = MAXIMUM_SIMILARITY_TOP_K + 1;
    assert_eq!(bounded.validate(), Err(VectorRefusal::TopKTooLarge));
    assert_eq!(
        SimilarityThreshold::minimum(f32::NAN),
        Err(VectorRefusal::InvalidThreshold)
    );
    assert_eq!(
        SimilarityThreshold::maximum_distance(f32::INFINITY),
        Err(VectorRefusal::InvalidThreshold)
    );
    assert_eq!(
        SimilarityThreshold::maximum_distance(-0.25),
        Err(VectorRefusal::InvalidThreshold)
    );

    let mut thresholded = query(SimilarityMetric::SquaredEuclideanDistance);
    thresholded.threshold = Some(SimilarityThreshold::minimum(0.5).unwrap());
    assert_eq!(
        thresholded.validate(),
        Err(VectorRefusal::ThresholdMetricMismatch)
    );

    assert!(conduit_ai::TemporalRetrievalWindow::new(2, 1).is_err());
}

#[test]
fn records_and_hits_preserve_exact_source_resource_and_temporal_provenance() {
    let record = VectorRecord {
        value: "bounded source value",
        embedding: embedding([1.0, 0.0, 0.0]),
        source_identity: "sign/source-7".into(),
        resource_identity: "resource/document-9".into(),
        metadata: vec![VectorMetadata {
            key: "language".into(),
            value: "en".into(),
        }],
        temporal_provenance: Some(provenance()),
    };
    record.validate().unwrap();
    let hit = SimilarityHit {
        value: record.value,
        score: SimilarityScore::from_similarity(0.75).unwrap(),
        rank: 1,
        index_generation: 12,
        source_identity: record.source_identity,
        resource_identity: record.resource_identity,
        temporal_provenance: record.temporal_provenance,
    };
    hit.validate_for(&query(SimilarityMetric::CosineSimilarity))
        .unwrap();
    assert_eq!(hit.source_identity, "sign/source-7");
    assert_eq!(hit.temporal_provenance.unwrap().event_at, Some(100));
}

#[test]
fn thresholds_do_not_turn_similarity_into_probability_or_truth() {
    let mut query = query(SimilarityMetric::CosineSimilarity);
    query.threshold = Some(SimilarityThreshold::minimum(0.8).unwrap());
    assert_eq!(
        query.admits_score(SimilarityScore::from_similarity(0.79).unwrap()),
        Ok(false)
    );
    assert_eq!(
        query.admits_score(SimilarityScore::from_squared_distance(0.1).unwrap()),
        Err(VectorRefusal::ThresholdMetricMismatch)
    );
    let encoded = serde_json::to_string(&SimilarityScore::from_similarity(0.9).unwrap()).unwrap();
    assert!(!encoded.contains("probability"));
    assert!(!encoded.contains("truth"));
}

#[test]
fn equal_scores_have_canonical_source_then_resource_order() {
    let hit = |source: &str, resource: &str| SimilarityHit {
        value: (),
        score: SimilarityScore::from_similarity(0.5).unwrap(),
        rank: 1,
        index_generation: 1,
        source_identity: source.into(),
        resource_identity: resource.into(),
        temporal_provenance: None,
    };
    assert!(canonical_hit_order(&hit("a", "z"), &hit("b", "a")).is_lt());
    assert!(canonical_hit_order(&hit("a", "a"), &hit("a", "b")).is_lt());
}

#[test]
fn canonical_serialization_is_stable_and_contains_no_storage_engine_detail() {
    let profile = profile(EmbeddingNormalization::None);
    let first = serde_json::to_string(&profile).unwrap();
    let second = serde_json::to_string(&profile).unwrap();
    assert_eq!(first, second);
    for forbidden in ["database", "hnsw", "ivf", "postgres", "sqlite"] {
        assert!(!first.contains(forbidden));
    }
}

#[test]
fn vector_vocabulary_round_trips_through_native_conduitese_owners() {
    let profile = profile(EmbeddingNormalization::None);
    assert_eq!(
        EmbeddingProfile::from_structured(profile.clone().into_structured().unwrap()).unwrap(),
        profile
    );
    assert!(EmbeddingProfile::new(
        CompatibleMetrics::new(true, false, false).unwrap(),
        3,
        String::new(),
        "model/fixture".into(),
        EmbeddingNormalization::None,
        "provider/fixture".into(),
        "space/fixture".into(),
    )
    .is_err());

    let embedding = Embedding::from_values(profile, vec![0.25, -0.5, 1.0]).unwrap();
    assert_eq!(
        Embedding::from_structured(embedding.clone().into_structured().unwrap()).unwrap(),
        embedding
    );
    assert_eq!(
        serde_json::to_value(&embedding).unwrap(),
        serde_json::json!({
            "profile": {
                "identity": "embedding/profile-1",
                "semantic_space_identity": "space/document-meaning-v1",
                "model_identity": "model/fixture-3d-v1",
                "provider_identity": "provider/reviewed-fixture-v1",
                "dimensions": 3,
                "normalization": "None",
                "compatible_metrics": {
                    "cosine_similarity": true,
                    "dot_product_similarity": true,
                    "squared_euclidean_distance": true
                }
            },
            "values": [0.25, -0.5, 1.0]
        })
    );

    let metadata = VectorMetadata::new("language".into(), "en".into()).unwrap();
    assert_eq!(
        VectorMetadata::from_structured(metadata.clone().into_structured().unwrap()).unwrap(),
        metadata
    );
    let filter = MetadataFilter::equal("language".into(), "en".into()).unwrap();
    assert_eq!(
        MetadataFilter::from_structured(filter.clone().into_structured().unwrap()).unwrap(),
        filter
    );

    let query = query(SimilarityMetric::CosineSimilarity);
    assert_eq!(
        SimilarityQuery::from_structured(query.clone().into_structured().unwrap()).unwrap(),
        query
    );
    assert!(SimilarityQuery::new(
        query.embedding.clone(),
        query.filters.clone(),
        query.metric,
        query.temporal_intent.clone(),
        query.threshold,
        0,
    )
    .is_err());

    let source = include_str!("../src/vector_retrieval.rs");
    for removed in [
        "pub struct EmbeddingProfile",
        "pub struct Embedding",
        "pub struct VectorMetadata",
        "pub enum MetadataFilter",
        "pub struct SimilarityQuery",
    ] {
        assert!(!source.contains(removed));
    }
}

#[path = "../../../architecture/plot/tests/common/allocation_probe.rs"]
#[allow(dead_code)]
mod allocation_probe;
#[global_allocator]
static ALLOCATOR: allocation_probe::Allocator = allocation_probe::Allocator;

#[test]
fn scoring_borrows_every_embedding_page_without_heap_work() {
    let dimensions = conduit_ai::MAXIMUM_EMBEDDING_DIMENSIONS;
    let mut profile = profile(EmbeddingNormalization::UnitLength);
    profile.dimensions = dimensions as u32;
    let mut values = vec![0.0; dimensions];
    for last in values.chunks_mut(1024) {
        *last.last_mut().unwrap() = 0.5;
    }
    let mut request = query(SimilarityMetric::CosineSimilarity);
    request.embedding = Embedding::from_values(profile.clone(), values.clone()).unwrap();
    values[dimensions - 1] = -0.5;
    let candidate = Embedding::from_values(profile, values).unwrap();
    for (metric, expected) in [
        (
            SimilarityMetric::CosineSimilarity,
            SimilarityScore::from_similarity(0.5).unwrap(),
        ),
        (
            SimilarityMetric::DotProductSimilarity,
            SimilarityScore::from_similarity(0.5).unwrap(),
        ),
        (
            SimilarityMetric::SquaredEuclideanDistance,
            SimilarityScore::from_squared_distance(1.0).unwrap(),
        ),
    ] {
        request.metric = metric;
        let (score, memory) = allocation_probe::observe(|| request.score(&candidate));
        assert_eq!(score, Ok(expected));
        assert_eq!(memory.allocation_attempts, 0);
        assert_eq!(memory.reallocations, 0);
        assert_eq!(memory.deallocations, 0);
    }
}

#[test]
fn direct_finite_score_checks_preserve_refusal_and_signed_zero() {
    use conduit_plot::rust_binding::NativeBindingRefusal;
    for number in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let (result, memory) =
            allocation_probe::observe(|| conduit_ai::FiniteF32::new(number.into()));
        assert_eq!(memory.allocation_attempts, 0);
        assert!(
            matches!(result, Err(NativeBindingRefusal::ViolatedConstraint {
            representation_path,
            refusal: conduit_core::ValueConstraintRefusal::FloatFinite,
        }) if representation_path.is_empty())
        );
        assert_eq!(
            SimilarityScore::from_similarity(number),
            Err(VectorRefusal::NonFiniteScore)
        );
        assert_eq!(
            SimilarityScore::from_squared_distance(number),
            Err(VectorRefusal::NonFiniteScore)
        );
    }
    let value = SimilarityScore::from_similarity(-0.0).unwrap();
    assert_eq!(value.value().to_bits(), (-0.0f32).to_bits());
}
