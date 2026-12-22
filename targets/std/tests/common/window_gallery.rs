//! Round-trip sealed worker features from synthetic tones only.
use conduit_ai::*;
use conduit_core::*;
use conduit_std_host as host;
use host::{
    hosted_vector_search::snapshot::{ExactVectorManifest, ExactVectorSnapshot},
    json_snapshot_file::SelectedJsonSnapshotResidence,
};
#[path = "gallery_search.rs"]
mod gallery_search;
#[path = "snapshot_selection.rs"]
mod selection;
pub(super) fn verify([a, b, repeat]: [Vec<f32>; 3]) {
    let profile = EmbeddingProfile {
        identity: "proof/window-f32@1".into(),
        semantic_space_identity: "proof/tone-22050-16000@1".into(),
        model_identity: "sha256:4026c25f3289465781123659e8013c53e1de1d6a97ba41c712e68848768c710e"
            .into(),
        provider_identity: "proof/ort-cpu".into(),
        dimensions: 256,
        normalization: EmbeddingNormalization::None,
        compatible_metrics: CompatibleMetrics::new(true, true, true).unwrap(),
    };
    let c = VectorIndexContract {
        index_identity: "proof/tones".into(),
        generation: 1,
        embedding_profile: profile.clone(),
        pool_id: ResourcePoolId::from("pool/tones"),
        class_id: ResourceClassId::from(VECTOR_INDEX_RESOURCE_CLASS),
        bounds: VectorIndexBounds {
            maximum_items: 2,
            maximum_storage_bytes: 16384,
            maximum_query_work_units: MAXIMUM_VECTOR_INDEX_QUERY_WORK_UNITS,
            maximum_results: 2,
            maximum_concurrent_queries: 1,
        },
    };
    let embed = |v| Embedding::from_values(profile.clone(), v).unwrap();
    let records = || {
        [a, b]
            .into_iter()
            .enumerate()
            .map(|(i, v)| ExactVectorSearchCandidate {
                record: VectorRecord {
                    value: format!("slot/{i}"),
                    embedding: embed(v),
                    source_identity: format!("tone/{i}"),
                    resource_identity: format!("record/{i}"),
                    metadata: vec![],
                    temporal_provenance: None,
                },
                temporal_source: TemporalSource::Event,
                boundary: None,
                transition: None,
                validity: TemporalValidity::Current,
            })
            .collect::<Vec<_>>()
    };
    const PRODUCER: &str = "CONDUIT_TEST_TONE_PRODUCER_ROOT";
    const COMMITTED: i32 = 73;
    let producer = std::env::var_os(PRODUCER);
    let temporary = producer.is_none().then(|| tempfile::tempdir().unwrap());
    let root = match &temporary {
        Some(dir) => dir.path(),
        None => std::path::Path::new(producer.as_ref().unwrap()),
    };
    let snapshots = root.join("snapshots");
    let storage = |r: &BoundedResourceRef, boot: &str, write| {
        let limit = conduit_std_offers::JSON_SNAPSHOT_MAXIMUM_BYTES;
        (
            selection::selection(&snapshots, boot, write, r.clone(), limit),
            selection::binding(boot, write, r.clone(), limit).0,
        )
    };
    let publish = |s: &ExactVectorSnapshot| {
        let (w, p) = storage(s.reference(), "producer", true);
        s.publish(&w, &p).unwrap();
    };
    if producer.is_some() {
        std::fs::create_dir(&snapshots).unwrap();
        std::fs::create_dir(root.join("state")).unwrap();
        let records = records();
        let m = ExactVectorManifest::prepare(&c, &records).unwrap();
        for item in &records {
            publish(&ExactVectorSnapshot::prepare(&c, std::slice::from_ref(item)).unwrap());
        }
        super::gallery_current::commit(root, m.root());
        std::process::exit(COMMITTED);
    }
    drop(records);
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            std::thread::current().name().unwrap(),
            "--ignored",
            "--test-threads=1",
            "--nocapture",
        ])
        .env(PRODUCER, root)
        .status()
        .unwrap();
    assert_eq!(child.code(), Some(COMMITTED));
    let reference = super::gallery_current::recover(root);
    let (reader, p) = storage(&reference, "consumer", false);
    let m = ExactVectorManifest::read(&c, &reader, &p).unwrap();
    let pages: Vec<_> = m
        .pages()
        .iter()
        .map(|r| storage(r, "consumer", false))
        .collect::<Vec<_>>();
    let grant = VectorIndexAuthorization {
        authority_identity: "proof/query".into(),
        authority: VectorIndexAuthority {
            query: true,
            insert: false,
            upsert: false,
            delete: false,
            maintain: false,
        },
    };
    let (adapter, lookup) = m
        .reopen("process/consumer", c.clone(), grant, &pages)
        .unwrap();
    let query = SimilarityQuery {
        embedding: embed(repeat),
        metric: SimilarityMetric::CosineSimilarity,
        top_k: 2,
        threshold: None,
        filters: MetadataFilters::from_values(vec![]).unwrap(),
        temporal_intent: None,
    };
    let result = gallery_search::search(
        adapter,
        serde_json::to_vec(&query).unwrap(),
        c.bounds.maximum_results,
    );
    assert_eq!(result.hits.len(), 2);
    let best = &result.hits[0];
    assert_eq!(best.source_identity, "tone/0");
    assert!(best.score.value() > result.hits[1].score.value());
    let r = lookup.locate(best).unwrap();
    let (reader, p) = storage(r, "fetch", false);
    let record = ExactVectorSnapshot::fetch_source(&c, r, best, &reader, &p).unwrap();
    assert_eq!(record.embedding.values_f32(), query.embedding.values_f32());
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
