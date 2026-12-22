//! Round-trip sealed worker features from synthetic tones only.
use conduit_ai::*;
use conduit_core::*;
use conduit_std_host as host;
use host::{
    hosted_vector_search::snapshot::{
        ExactVectorChange, ExactVectorManifest, ExactVectorSnapshot, PreparedPagedRevision,
        SnapshotRefusal,
    },
    json_snapshot_file::SelectedJsonSnapshotResidence,
};
#[path = "window_cleanup.rs"]
mod cleanup;
#[path = "gallery_search.rs"]
mod gallery_search;
#[path = "snapshot_selection.rs"]
mod selection;
#[path = "window_current.rs"]
mod window_current;
#[path = "window_face.rs"]
mod window_face;
use host::hosted_microphone::{
    FiniteCaptureSource, PlaybackEchoTurn, QualifiedRecognitionInterval,
};
use window_current::Current;
pub(super) const PRODUCER: &str = "CONDUIT_TEST_TONE_PRODUCER_ROOT";
pub(super) fn verify(
    introductions: Option<[String; 2]>,
    [(foreign, a), (_, b), (_, alternate), (window, repeat), (restarted, replay), (other_window, other_repeat), (unknown_window, unseen)]: [(QualifiedRecognitionInterval, Vec<f32>);
        7],
    active: FiniteCaptureSource,
    turn: &PlaybackEchoTurn<'_>,
    second: &PlaybackEchoTurn<'_>,
    unknown: &PlaybackEchoTurn<'_>,
) {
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
            maximum_items: 3,
            maximum_storage_bytes: 16384,
            maximum_query_work_units: MAXIMUM_VECTOR_INDEX_QUERY_WORK_UNITS,
            maximum_results: 3,
            maximum_concurrent_queries: 1,
        },
    };
    let embed = |v| Embedding::from_values(profile.clone(), v).unwrap();
    let prepare_records = |tones: Vec<(usize, Vec<f32>)>| {
        tones
            .into_iter()
            .enumerate()
            .map(|(i, (slot, v))| ExactVectorSearchCandidate {
                record: VectorRecord {
                    value: format!("slot/{slot}"),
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

    const STAGED: i32 = 73;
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
    let deletion = |m: &ExactVectorManifest, boot: &str| {
        let selections: Vec<_> = m.pages().iter().map(|r| storage(r, boot, false)).collect();
        cleanup::deletion(&c, m, &selections, "tone/0")
    };
    if producer.is_some() {
        std::fs::create_dir(&snapshots).unwrap();
        std::fs::create_dir(root.join("state")).unwrap();
        let records = prepare_records(vec![(0, a), (1, b), (1, alternate)]);
        let m = ExactVectorManifest::prepare(&c, &records).unwrap();
        for item in &records {
            publish(&ExactVectorSnapshot::prepare(&c, std::slice::from_ref(item)).unwrap());
        }
        publish(m.root());
        let initial = Current {
            manifest: m.root().reference().encode().unwrap(),
            consent_revision: 5,
            indexed_consent_revision: 5,
            consent_current: [true, true],
            binding_revision: 3,
            bindings: introductions.unwrap().map(Some),
        };
        let bytes = serde_json::to_vec(&initial).unwrap();
        super::gallery_current::commit(root, &Current::reference(&bytes), &bytes, None);
        let candidate = deletion(&m, "editor");
        assert_eq!(candidate.pages().len(), 2);
        for page in candidate.pages() {
            publish(page);
        }
        // Exit after the successor pages, before the manifest or KEEP change.
        std::process::exit(STAGED);
    }
    drop((b, alternate));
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
    assert_eq!(child.code(), Some(STAGED));
    let (prior, json, body) = super::gallery_current::recover(root, 10);
    let owner = Current::open(&prior, &json).unwrap();
    let reference = BoundedResourceRef::decode(&owner.manifest).unwrap();
    let (reader, gear) = storage(&reference, "manifest", false);
    let m = ExactVectorManifest::read(&c, &reader, &gear).unwrap();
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
    let mut policy = window_current::QueryPolicy::prepare();
    let (adapter, lookup) = policy
        .with_search(&owner, &m, || {
            m.reopen("process/consumer", c.clone(), grant.clone(), &pages)
                .unwrap()
        })
        .unwrap();
    let query = SimilarityQuery {
        embedding: embed(repeat),
        metric: SimilarityMetric::CosineSimilarity,
        top_k: 3,
        threshold: None,
        filters: MetadataFilters::from_values(vec![]).unwrap(),
        temporal_intent: None,
    };
    // Bind the prepared adapter to the manifest it actually opened. Recheck
    // Current on every delivery, even when no pages need to be read again.
    let mut prepared = gallery_search::PreparedSearch::prepare(adapter, c.bounds.maximum_results);
    let mut search =
        |policy: &mut window_current::QueryPolicy, current: &Current, request: &SimilarityQuery| {
            policy.with_search(current, &m, || {
                prepared.run(serde_json::to_vec(request).unwrap())
            })
        };
    let result = search(&mut policy, &owner, &query).unwrap();
    assert_eq!(result.hits.len(), 3);
    let best = &result.hits[0];
    assert_eq!(best.source_identity, "tone/0");
    assert!(best.score.value() > result.hits[1].score.value());
    let r = lookup.locate(best).unwrap();
    let (reader, p) = storage(r, "fetch", false);
    let record = ExactVectorSnapshot::fetch_source(&c, r, best, &reader, &p).unwrap();
    assert_eq!(record.embedding.values_f32(), query.embedding.values_f32());
    let [projection, later, stranger] =
        window_face::Projection::turns([turn, second, unknown], active, &owner);
    // Independent adverse fixture. Two distinct profiles have byte-identical
    // features. Neither profile may win on index order or a perfect score.
    {
        let mut tied_contract = c.clone();
        tied_contract.index_identity = "proof/ambiguous".into();
        let duplicate = query.embedding.values_f32();
        let records = prepare_records(vec![(0, duplicate.clone()), (1, duplicate)]);
        let tied = ExactVectorManifest::prepare(&tied_contract, &records).unwrap();
        for item in &records {
            publish(
                &ExactVectorSnapshot::prepare(&tied_contract, std::slice::from_ref(item)).unwrap(),
            );
        }
        publish(tied.root());
        let tied_owner = Current {
            manifest: tied.root().reference().encode().unwrap(),
            ..owner.clone()
        };
        // Replace only the gallery after search, keeping all revisions equal.
        assert_eq!(c.generation, tied_contract.generation);
        assert_ne!(owner.manifest, tied_owner.manifest);
        projection.check(&result, &m, c.generation, &tied_owner, window, false);
        let reads: Vec<_> = tied
            .pages()
            .iter()
            .map(|r| storage(r, "ambiguous", false))
            .collect();
        let (adapter, _) = policy
            .with_search(&tied_owner, &tied, || {
                tied.reopen("process/ambiguous", tied_contract, grant.clone(), &reads)
                    .unwrap()
            })
            .unwrap();
        let tied_hits = gallery_search::search(
            adapter,
            serde_json::to_vec(&query).unwrap(),
            c.bounds.maximum_results,
        );
        assert!(search(&mut policy, &tied_owner, &query).is_none());
        assert_eq!(tied_hits.hits.len(), 2);
        assert_ne!(tied_hits.hits[0].value, tied_hits.hits[1].value);
        for hit in &tied_hits.hits {
            assert_eq!(hit.score, best.score);
        }
        let [first, _, _] =
            window_face::Projection::turns([turn, second, unknown], active, &tied_owner);
        assert!(first
            .check(&tied_hits, &tied, c.generation, &tied_owner, window, false)
            .is_none());
    }
    // The held-out tone has its own valid committed interval and the same
    // words. A complete, ordered search alone cannot justify a label.
    let unseen_query = SimilarityQuery {
        embedding: embed(unseen),
        ..query.clone()
    };
    let unseen_result = search(&mut policy, &owner, &unseen_query).unwrap();
    assert_eq!(unseen_result.hits.len(), 3);
    let bins: Vec<_> = unseen_result
        .hits
        .iter()
        .map(|hit| ((f64::from(hit.score.value()) + 1.0) * 1_000_000.0).round() as u64)
        .collect();
    let competitor = unseen_result
        .hits
        .iter()
        .position(|hit| hit.value != unseen_result.hits[0].value)
        .unwrap();
    assert!(bins[0] > bins[competitor] && bins[0] < 2_000_000);
    assert_eq!(unknown_window, active.qualify(unknown.interval()).unwrap());
    assert!(stranger
        .check(
            &unseen_result,
            &m,
            c.generation,
            &owner,
            unknown_window,
            false
        )
        .is_none());
    let other_query = SimilarityQuery {
        embedding: embed(other_repeat),
        ..query.clone()
    };
    let second_result = search(&mut policy, &owner, &other_query).unwrap();
    assert_eq!(second_result.hits[0].source_identity, "tone/1");
    assert_eq!(second_result.hits[1].source_identity, "tone/2");
    assert_eq!(second_result.hits[2].source_identity, "tone/0");
    assert_eq!(second_result.hits[0].value, second_result.hits[1].value);
    assert_ne!(second_result.hits[0].value, second_result.hits[2].value);
    let limited_query = SimilarityQuery {
        top_k: 2,
        ..other_query.clone()
    };
    let prefix = search(&mut policy, &owner, &limited_query).unwrap();
    assert_eq!(prefix.hits.as_slice(), &second_result.hits[..2]);
    assert!(later
        .check(&prefix, &m, c.generation, &owner, other_window, false)
        .is_none());
    // The later result arrives first. Identical transcripts cannot select a row.
    let sam = later.check(&second_result, &m, c.generation, &owner, other_window, true);
    let alex = projection.check(&result, &m, c.generation, &owner, window, true);
    projection.check(
        &second_result,
        &m,
        c.generation,
        &owner,
        other_window,
        false,
    );
    later.check(&result, &m, c.generation, &owner, window, false);
    projection.check_pair([sam.unwrap(), alex.unwrap()]);
    // Repeat the private projection with corroboration required. The
    // exact singleton must lose its label despite its perfect top score.
    let [single, pair, held_out] =
        window_face::Projection::turns([turn, second, unknown], active, &owner)
            .map(window_face::Projection::require_pair);
    single.check(&result, &m, c.generation, &owner, window, false);
    pair.check(&prefix, &m, c.generation, &owner, other_window, false);
    pair.check(&second_result, &m, c.generation, &owner, other_window, true);
    held_out.check(
        &unseen_result,
        &m,
        c.generation,
        &owner,
        unknown_window,
        false,
    );
    // Same tone at another offset, then the same offset on a new Boot.
    for (process, source, values) in [
        ("process/earlier", foreign, a),
        ("process/restarted", restarted, replay),
    ] {
        assert_ne!(source, window);
        let (other, _) = policy
            .with_search(&owner, &m, || {
                m.reopen(process, c.clone(), grant.clone(), &pages).unwrap()
            })
            .unwrap();
        let other_query = SimilarityQuery {
            embedding: embed(values),
            ..query.clone()
        };
        let other_result = gallery_search::search(
            other,
            serde_json::to_vec(&other_query).unwrap(),
            c.bounds.maximum_results,
        );
        assert_eq!(other_result.hits, result.hits);
        projection.check(&other_result, &m, c.generation, &owner, source, false);
    }
    drop(prepared);
    let correction = owner.corrected_first_binding("Aleks");
    let bytes = serde_json::to_vec(&correction).unwrap();
    let (corrected_ref, stored, body) = crate::introduction::during_review(
        root,
        owner.binding_revision,
        &prior,
        body,
        12,
        &Current::reference(&bytes),
        &bytes,
    );
    assert_eq!(corrected_ref, Current::reference(&bytes));
    assert!(Current::open(&corrected_ref, &json).is_none());
    let corrected = Current::open(&corrected_ref, &stored).unwrap();
    assert_eq!(corrected.manifest, owner.manifest);
    projection.check(&result, &m, c.generation, &corrected, window, false);
    let (reader, gear) = storage(&reference, "corrected", false);
    let selected = ExactVectorManifest::read(&c, &reader, &gear).unwrap();
    let reads: Vec<_> = selected
        .pages()
        .iter()
        .map(|r| storage(r, "corrected", false))
        .collect();
    let (adapter, _) = policy
        .with_search(&corrected, &selected, || {
            selected
                .reopen("process/corrected", c.clone(), grant.clone(), &reads)
                .unwrap()
        })
        .unwrap();
    let mut prepared = gallery_search::PreparedSearch::prepare(adapter, c.bounds.maximum_results);
    let mut corrected_search = |current: &Current| {
        policy.with_search(current, &selected, || {
            prepared.run(serde_json::to_vec(&query).unwrap())
        })
    };
    let refreshed = corrected_search(&corrected).unwrap();
    assert_eq!(refreshed.hits, result.hits);
    let [renamed, _, _] =
        window_face::Projection::turns([turn, second, unknown], active, &corrected);
    assert_eq!(
        renamed
            .check(
                &refreshed,
                &selected,
                c.generation,
                &corrected,
                window,
                true
            )
            .unwrap()
            .1,
        "Aleks"
    );
    // Confirm before withdrawal but delay the write until the new Boot.
    let delayed = serde_json::to_vec(&corrected.corrected_first_binding("Alec")).unwrap();
    let withdrawn = corrected.withdraw_first();
    assert!(corrected_search(&withdrawn).is_none());
    drop(prepared);
    let encoded = serde_json::to_vec(&withdrawn).unwrap();
    let (withdrawal, persisted, body) = crate::introduction::during_review(
        root,
        corrected.binding_revision,
        &corrected_ref,
        body,
        15,
        &Current::reference(&encoded),
        &encoded,
    );
    assert_eq!(withdrawal, Current::reference(&encoded));
    assert!(Current::open(&withdrawal, &json).is_none());
    super::gallery_current::reject_stale(
        root,
        &Current::reference(&delayed),
        &delayed,
        &corrected_ref,
        &body,
    );
    let revoked = Current::open(&withdrawal, &persisted).unwrap();
    renamed.check(&refreshed, &selected, c.generation, &revoked, window, false);
    assert_eq!(revoked.manifest, owner.manifest);
    assert!(policy
        .with_search(&revoked, &m, || panic!("withdrawn gallery opened"))
        .is_none());
    assert_eq!(revoked.consent_current, [false, true]);
    assert_eq!(revoked.bindings, [None, Some("Sam".into())]);
    // Keep the pre-withdrawal result in flight. No new query is authorized
    // by the continued existence of the old pages.
    projection.check(&result, &m, c.generation, &revoked, window, false);
    let candidate = deletion(&m, "reconcile");
    assert_eq!(candidate.predecessor(), &reference);
    for page in candidate.pages() {
        let (writer, p) = storage(page.reference(), "reconcile", true);
        page.reconcile_publication(&writer, &p).unwrap();
    }
    let successor = candidate.manifest().root();
    let (writer, gear) = storage(successor.reference(), "revision", true);
    successor.publish(&writer, &gear).unwrap();
    let revised = Current {
        manifest: successor.reference().encode().unwrap(),
        indexed_consent_revision: revoked.consent_revision,
        ..revoked
    };
    let revised_bytes = serde_json::to_vec(&revised).unwrap();
    super::gallery_current::commit(
        root,
        &Current::reference(&revised_bytes),
        &revised_bytes,
        Some((&withdrawal, body, 19)),
    );
    let (latest, bytes, biography) = super::gallery_current::recover(root, 20);
    assert!(Current::open(&latest, &json).is_none());
    assert!(Current::open(&prior, &bytes).is_none());
    let recovered = Current::open(&latest, &bytes).unwrap();
    assert_eq!(recovered.consent_current, [false, true]);
    assert_eq!(recovered.bindings, [None, Some("Sam".into())]);
    assert_eq!(
        (recovered.consent_revision, recovered.binding_revision),
        (6, 5)
    );
    let current = BoundedResourceRef::decode(&recovered.manifest).unwrap();
    assert_eq!(&current, candidate.manifest().root().reference());
    assert!(policy
        .with_search(&recovered, &m, || panic!("old manifest opened"))
        .is_none());
    let mut next = c.clone();
    next.generation = candidate.proposed_mutation().generation;
    assert!(matches!(
        ExactVectorManifest::from_json_text(&next, &reference, m.root().json_text()),
        Err(SnapshotRefusal::WrongGeneration)
    ));
    let (reader, gear) = storage(&current, "manifest-revised", false);
    let updated = ExactVectorManifest::read(&next, &reader, &gear).unwrap();
    let reads: Vec<_> = updated
        .pages()
        .iter()
        .map(|r| storage(r, "revised", false))
        .collect();
    let (adapter, lookup) = policy
        .with_search(&recovered, &updated, || {
            updated
                .reopen("process/revised", next.clone(), grant, &reads)
                .unwrap()
        })
        .unwrap();
    assert!(matches!(
        lookup.locate(best),
        Err(SnapshotRefusal::WrongGeneration)
    ));
    let hits = gallery_search::search(
        adapter,
        serde_json::to_vec(&query).unwrap(),
        c.bounds.maximum_results,
    );
    let generation = candidate.proposed_mutation().generation;
    projection.check(&result, &m, generation, &recovered, window, false);
    projection.check(&hits, &updated, generation, &recovered, window, false);
    assert_eq!(hits.hits.len(), 2);
    assert!(hits.hits.iter().all(|hit| hit.value == "slot/1"));
    cleanup::withdraw_remaining(root, next, latest, recovered, biography, &mut policy);
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
