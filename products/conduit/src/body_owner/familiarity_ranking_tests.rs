use super::proof::{ranker, read};
use conduit_core::StructuredInfoValue;
#[test]
fn margin_uses_the_first_distinct_profile_in_a_complete_exact_ranking() {
    let program = super::super::program(
        include_str!("../../../../plots/live-conversation/familiarity-ranking.conduit"),
        "familiarity-ranking",
    );
    let mut two = ranker(program.clone(), 9, 2);
    let mut zero = ranker(program.clone(), 9, 0);
    let mut reduce = ranker(program, 9, 1);
    let mut display = super::display_policy();
    let mut visible = |state: &StructuredInfoValue, slot| {
        display(&[
            ("result_generation", read(state, "generation")),
            ("gallery_generation", 9),
            ("winner_slot", read(state, "winner")),
            ("binding_slot", slot),
            ("support_met", read(state, "support_met")),
            ("score", read(state, "score")),
            ("separation", read(state, "separation")),
            ("comparison_complete", read(state, "comparison_complete")),
        ])
    };
    let scored = cosine_fixture();
    let result = reduce(4, &scored);
    assert_eq!(read(&result, "winner"), 42);
    assert_eq!(read(&result, "separation"), 20);
    assert!(visible(&result, 42));
    assert!(!visible(&reduce(4, &scored[..3]), 42));
    let hits = [(1, 9, 0, 98), (2, 9, 0, 97), (3, 9, 4, 85), (4, 9, 8, 63)];
    let supported = two(4, &hits);
    assert_eq!(read(&supported, "score"), 97);
    assert_eq!(read(&supported, "separation"), 12);
    assert!(visible(&supported, 0));
    assert!(!visible(&zero(4, &hits), 0));
    let isolated = [(1, 9, 0, 98), (2, 9, 4, 85), (3, 9, 0, 84)];
    assert!(visible(&reduce(3, &isolated), 0));
    let insufficient = two(3, &isolated);
    assert_eq!(read(&insufficient, "comparison_complete"), 1);
    assert_eq!(read(&insufficient, "support_met"), 0);
    assert!(!visible(&insufficient, 0));
    let narrow = [hits[0], (2, 9, 0, 90), hits[2]];
    assert!(!visible(&two(3, &narrow), 0));
    let ranked = reduce(4, &hits);
    assert_eq!(read(&ranked, "winner"), 0);
    assert!(visible(&ranked, 0));
    assert!(!visible(&ranked, 42));
    assert_eq!(read(&ranked, "score"), 98);
    assert_eq!(read(&ranked, "separation"), 13);
    assert_eq!(read(&ranked, "comparison_complete"), 1);
    for prefix in 0..4 {
        assert_eq!(read(&reduce(4, &hits[..prefix]), "comparison_complete"), 0);
    }
    assert_eq!(read(&reduce(2, &hits[..2]), "comparison_complete"), 0);
    let tied = reduce(2, &[hits[0], (2, 9, 2, 98)]);
    assert_eq!(read(&tied, "comparison_complete"), 1);
    assert_eq!(read(&tied, "separation"), 0);
    assert!(!visible(&tied, 0));
    for bad in [
        (0, 9, 4, 90),
        (1, 9, 4, 90),
        (3, 9, 4, 90),
        (2, 8, 4, 90),
        (2, 9, 4, 99),
    ] {
        let state = reduce(4, &[hits[0], bad, hits[2], hits[3]]);
        assert_eq!(read(&state, "valid"), 0, "{bad:?}");
        assert_eq!(read(&state, "comparison_complete"), 0);
    }
    assert_eq!(read(&reduce(3, &hits), "comparison_complete"), 0);
}

// Use the ordinary scorer and canonical order. Only this synthetic fixture
// has nonnegative cosines with exact hundredth-scale expected values.
fn cosine_fixture() -> Vec<(u64, u64, u64, u64)> {
    use conduit_ai::{
        canonical_hit_order, CompatibleMetrics, Embedding, EmbeddingNormalization,
        EmbeddingProfile, MetadataFilters, SimilarityHit, SimilarityMetric, SimilarityQuery,
    };
    let embedding = |x, y| {
        let mut values = vec![0.0; 256];
        values[0] = x;
        values[1] = y;
        Embedding::from_values(
            EmbeddingProfile {
                identity: "embedding/fixture".into(),
                semantic_space_identity: "space/fixture".into(),
                model_identity: "model/fixture".into(),
                provider_identity: "provider/fixture".into(),
                dimensions: 256,
                normalization: EmbeddingNormalization::None,
                compatible_metrics: CompatibleMetrics::new(true, true, true).unwrap(),
            },
            values,
        )
        .unwrap()
    };
    let query = SimilarityQuery {
        embedding: embedding(1.0, 0.0),
        metric: SimilarityMetric::CosineSimilarity,
        top_k: 4,
        threshold: None,
        filters: MetadataFilters::from_values(vec![]).unwrap(),
        temporal_intent: None,
    };
    let mut hits: Vec<_> = [
        (7, 3.0, 4.0),
        (42, 24.0, 7.0),
        (11, 4.0, 3.0),
        (42, 1.0, 0.0),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (slot, x, y))| SimilarityHit {
        value: slot,
        score: query.score(&embedding(x, y)).unwrap(),
        rank: 1,
        index_generation: 9,
        source_identity: format!("source/{i}"),
        resource_identity: format!("resource/{i}"),
        temporal_provenance: None,
    })
    .collect();
    hits.sort_by(canonical_hit_order);
    hits.into_iter()
        .enumerate()
        .map(|(index, mut hit)| {
            hit.rank = index as u32 + 1;
            hit.validate_for(&query).unwrap();
            (
                u64::from(hit.rank),
                hit.index_generation,
                hit.value,
                (100.0 * hit.score.value()).round() as u64,
            )
        })
        .collect()
}
