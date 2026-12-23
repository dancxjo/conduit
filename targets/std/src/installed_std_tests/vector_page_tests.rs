//! The child inherits only a manifest reference and a temporary working directory.
use super::*;
use crate::hosted_vector_search::snapshot::{ExactVectorManifest, MAXIMUM_EXACT_PAGES as N};

use crate as host;
#[path = "vector_gallery_play.rs"]
mod gallery_margin;
#[path = "../../tests/common/gallery_search.rs"]
mod gallery_play;

fn contract() -> VectorIndexContract {
    let mut c = state().contract;
    c.embedding_profile.dimensions = 256;
    c.bounds.maximum_results = N as u32;
    c.bounds.maximum_items = N as u32;
    c.bounds.maximum_storage_bytes = 128 * 1024;
    c
}
fn corpus() -> Vec<ExactVectorSearchCandidate<String>> {
    let c = contract();
    (0..N)
        .map(|i| {
            let mut item = candidates().remove(0);
            let mut values = vec![0.0625; 256];
            values[..i].fill(-0.0625);
            item.record.embedding =
                Embedding::from_values(c.embedding_profile.clone(), values).unwrap();
            item.record.source_identity = format!("source/{i:02}");
            item.record.resource_identity = format!("record/{i:02}");
            item.record.value = format!("slot/{}", i / 3);
            item
        })
        .collect()
}

fn recover(root: &Path, reference: &BoundedResourceRef) {
    let c = contract();
    let (selected, read) = storage(root, "new-boot", false, reference);
    let manifest = ExactVectorManifest::read(&c, &selected, &read).unwrap();
    assert_eq!(manifest.pages().len(), N);
    let mut pages: Vec<_> = manifest
        .pages()
        .iter()
        .map(|r| storage(root, "new-boot", false, r))
        .collect();
    let inventory =
        |pages: &[_], value: &str| manifest.sources_for_value(&c, reference, pages, value);
    assert_eq!(
        inventory(&pages, "slot/3").unwrap(),
        ["source/09", "source/10", "source/11"]
    );
    assert!(inventory(&pages, "slot/absent").unwrap().is_empty());
    assert!(matches!(
        inventory(&pages[..N - 1], "slot/absent"),
        Err(SnapshotRefusal::WrongContent)
    ));
    assert!(matches!(
        manifest.sources_for_value(&c, &manifest.pages()[0], &pages, "slot/3"),
        Err(SnapshotRefusal::WrongContent)
    ));
    let open = |pages: &[_]| manifest.reopen("process/paged", c.clone(), grant(), pages);
    assert!(matches!(
        open(&pages[..N - 1]),
        Err(SnapshotRefusal::WrongContent)
    ));
    pages.swap(0, 1);
    assert!(matches!(open(&pages), Err(SnapshotRefusal::WrongContent)));
    pages.swap(0, 1);
    let authority = std::mem::take(&mut pages[N - 1].1.authority);
    assert!(open(&pages).is_err());
    assert!(inventory(&pages, "slot/3").is_err());
    pages[N - 1].1.authority = authority;
    let mut denied = grant();
    denied.authority.query = false;
    assert!(matches!(
        manifest.reopen("process/paged", c.clone(), denied, &pages),
        Err(SnapshotRefusal::Resource(
            conduit_ai::VectorIndexResourceRefusal::QueryNotAuthorized
        ))
    ));
    let mut values = vec![0.0625; 256];
    values[..N - 1].fill(-0.0625);
    let mut query = conduit_ai::SimilarityQuery {
        embedding: Embedding::from_values(c.embedding_profile.clone(), values).unwrap(),
        metric: SimilarityMetric::CosineSimilarity,
        top_k: N as u32,
        threshold: None,
        filters: conduit_ai::MetadataFilters::from_values(vec![]).unwrap(),
        temporal_intent: None,
    };
    let start = std::time::Instant::now();
    let (adapter, lookup) = open(&pages).unwrap();
    let opened = start.elapsed();
    let search_start = std::time::Instant::now();
    let mut prepared = gallery_play::PreparedSearch::prepare(adapter, c.bounds.maximum_results);
    let setup = search_start.elapsed();
    let full = serde_json::to_vec(&query).unwrap();
    let result = prepared.run(full.clone());
    let mut first = query.clone();
    first.embedding = corpus()[0].record.embedding.clone();
    first.top_k = 1;
    let one = serde_json::to_vec(&first).unwrap();
    // Separate Plays share only the installed Host and verified Plan.
    let mut timings = [[std::time::Duration::ZERO; 9]; 2];
    let [single_samples, full_samples] = &mut timings;
    for (single_time, full_time) in single_samples.iter_mut().zip(full_samples) {
        for (workload, (bytes, elapsed)) in [(one.clone(), single_time), (full.clone(), full_time)]
            .into_iter()
            .enumerate()
        {
            let start = std::time::Instant::now();
            let next = prepared.run(bytes);
            *elapsed = start.elapsed();
            assert_eq!(next.candidate_count, N as u32);
            if workload == 0 {
                assert_eq!(next.hits.len(), 1);
                assert_eq!(next.hits[0].source_identity, "source/00");
                assert_eq!(
                    next.hits[0].index_generation,
                    result.hits[0].index_generation
                );
                assert_eq!(next.hits[0].score.value(), 1.0);
            } else {
                assert_eq!(next.hits, result.hits);
            }
        }
    }
    for samples in &mut timings {
        samples.sort_unstable();
    }
    let [single, all] = timings.map(|samples| samples[4]);
    assert_eq!(result.hits.len(), N);
    assert_eq!(result.candidate_count, N as u32);
    // Include a distinct competitor, but omit most of the authorized gallery.
    query.top_k = 4;
    let (limited, _) = open(&pages).unwrap();
    let partial = gallery_play::search(
        limited,
        serde_json::to_vec(&query).unwrap(),
        c.bounds.maximum_results,
    );
    assert_eq!(partial.candidate_count, N as u32);
    assert_eq!(partial.hits, result.hits[..4]);
    gallery_margin::verify_margin(&result, &partial, c.generation, manifest.pages().len());

    assert_eq!(result.hits[0].score.value(), 1.0);
    let mut stale = result.hits[0].clone();
    stale.index_generation += 1;
    assert!(matches!(
        lookup.locate(&stale),
        Err(SnapshotRefusal::WrongGeneration)
    ));
    let mut absent = result.hits[0].clone();
    absent.source_identity = "source/absent".into();
    assert!(matches!(
        lookup.locate(&absent),
        Err(SnapshotRefusal::SourceMismatch)
    ));
    for (offset, hit) in result.hits.iter().enumerate() {
        let i = N - 1 - offset;
        assert_eq!(hit.source_identity, format!("source/{i:02}"));
        let located = lookup.locate(hit).unwrap();
        let (selected, read) = storage(root, "fresh-fetch", false, located);
        let record = ExactVectorSnapshot::fetch_source(&c, located, hit, &selected, &read).unwrap();
        assert_eq!(record.value, format!("slot/{}", i / 3));
    }
    use crate::hosted_vector_search::snapshot::{ExactVectorChange, PreparedPagedRevision};
    let mut editor = grant();
    editor.authority.query = false;
    editor.authority.upsert = true;
    editor.authority_identity = "correct".into();
    let handle = VectorIndexState::new(c.clone(), vec![editor.clone()])
        .unwrap()
        .handle("correct")
        .unwrap();
    let mut correction = corpus().pop().unwrap();
    correction.record.value = "corrected".into();
    let start = std::time::Instant::now();
    let revised = PreparedPagedRevision::prepare(
        &c,
        reference,
        &manifest,
        &pages,
        editor,
        &handle,
        "correction".into(),
        ExactVectorChange::Upsert(&correction),
    )
    .unwrap();
    for item in revised
        .pages()
        .iter()
        .chain(std::iter::once(revised.manifest().root()))
    {
        let (writer, gear) = storage(root, "update", true, item.reference());
        item.publish(&writer, &gear).unwrap();
    }
    let published = start.elapsed();
    eprintln!("records={N} reopen={opened:?} setup={setup:?} median_play_top1={single:?} median_play_full={all:?} prepare_and_publish_upsert={published:?}");
    let mut next = c.clone();
    next.generation = revised.proposed_mutation().generation;
    let (reader, gear) = storage(
        root,
        "revised",
        false,
        revised.manifest().root().reference(),
    );
    let fresh = ExactVectorManifest::read(&next, &reader, &gear).unwrap();
    let reads: Vec<_> = fresh
        .pages()
        .iter()
        .map(|r| storage(root, "revised", false, r))
        .collect();
    let (adapter, revised_lookup) = fresh
        .reopen("process/corrected", next.clone(), grant(), &reads)
        .unwrap();
    let corrected = gallery_play::search(
        adapter,
        serde_json::to_vec(&query).unwrap(),
        next.bounds.maximum_results,
    );
    let best = &corrected.hits[0];
    assert_eq!(best.value, "corrected");
    assert!(matches!(
        revised_lookup.locate(&result.hits[0]),
        Err(SnapshotRefusal::WrongGeneration)
    ));
    let page = revised_lookup.locate(best).unwrap();
    let (reader, gear) = storage(root, "corrected-fetch", false, page);
    assert_eq!(
        ExactVectorSnapshot::fetch_source(&next, page, best, &reader, &gear)
            .unwrap()
            .value,
        "corrected"
    );
}

#[test]
fn fresh_process_opens_complete_paged_corpus_and_searches_the_last_page() {
    const CHILD: &str = "CONDUIT_TEST_EXACT_PAGE_ROOT";
    if let Ok(encoded) = std::env::var(CHILD) {
        let bytes: Vec<u8> = serde_json::from_str(&encoded).unwrap();
        recover(Path::new("."), &BoundedResourceRef::decode(&bytes).unwrap());
        return;
    }
    let c = contract();
    let root = tempfile::tempdir().unwrap();
    let records = corpus();
    let manifest = ExactVectorManifest::prepare(&c, &records).unwrap();
    for (record, expected) in records.iter().zip(manifest.pages()) {
        assert_eq!(
            &publish(root.path(), &c, std::slice::from_ref(record)),
            expected
        );
    }
    let reference = manifest.root().reference();
    let (writer, write) = storage(root.path(), "original", true, reference);
    manifest.root().publish(&writer, &write).unwrap();
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            std::thread::current().name().unwrap(),
            "--test-threads=1",
            "--nocapture",
        ])
        .current_dir(root.path())
        .env(
            CHILD,
            serde_json::to_string(&reference.encode().unwrap()).unwrap(),
        )
        .output()
        .unwrap();
    eprint!("{}", String::from_utf8_lossy(&child.stderr));
    assert!(
        child.status.success()
            && String::from_utf8_lossy(&child.stdout).contains("1 passed; 0 failed"),
        "{} {}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}

#[test]
fn canonical_pages_charge_the_manifest_and_all_pages_before_reopen() {
    let mut records = corpus();
    let mut c = contract();
    let manifest = ExactVectorManifest::prepare(&c, &records).unwrap();
    let root = manifest.root().reference();
    let bytes = root.extent.bytes + manifest.pages().iter().map(|r| r.extent.bytes).sum::<u64>();
    assert!(bytes > 4096);
    eprintln!(
        "paged records={N} dimensions=256 payload_bytes={bytes} manifest_bytes={}",
        root.extent.bytes
    );
    c.bounds.maximum_storage_bytes = bytes;
    records.reverse();
    assert_eq!(
        ExactVectorManifest::prepare(&c, &records)
            .unwrap()
            .root()
            .reference(),
        root
    );
    c.bounds.maximum_storage_bytes -= 1;
    assert!(matches!(
        ExactVectorManifest::prepare(&c, &records),
        Err(SnapshotRefusal::Capacity)
    ));
    c.bounds.maximum_storage_bytes = bytes;
    records[1] = records[0].clone();
    assert!(matches!(
        ExactVectorManifest::prepare(&c, &records),
        Err(SnapshotRefusal::Resource(
            conduit_ai::VectorIndexResourceRefusal::SourceAlreadyPresent
        ))
    ));
}

#[test]
fn missing_file_refuses_the_whole_corpus_even_with_every_read_selected() {
    let c = contract();
    let root = tempfile::tempdir().unwrap();
    let records = corpus();
    let manifest = ExactVectorManifest::prepare(&c, &records[..2]).unwrap();
    publish(root.path(), &c, &records[..1]);
    let reads: Vec<_> = manifest
        .pages()
        .iter()
        .map(|r| storage(root.path(), "reader", false, r))
        .collect();
    assert!(matches!(
        manifest.reopen("process/partial", c.clone(), grant(), &reads),
        Err(SnapshotRefusal::Storage(
            crate::json_snapshot_file::JsonSnapshotFileRefusal::File(
                conduit_linux_snapshot_store::FileSnapshotRefusal::Missing
            )
        ))
    ));
    publish(root.path(), &c, &records[1..2]);
    manifest
        .reopen("process/complete", c, grant(), &reads)
        .unwrap();
}

#[test]
fn readback_requires_the_current_exact_manifest_and_bounded_bytes() {
    let mut c = contract();
    let records = corpus();
    let manifest = ExactVectorManifest::prepare(&c, &records).unwrap();
    let reference = manifest.root().reference();
    let bytes = manifest.root().json_text();
    let check = |input: &[u8]| ExactVectorManifest::from_json_text(&c, reference, input);
    assert_eq!(check(bytes).unwrap().pages(), manifest.pages());
    let mut altered = bytes.to_vec();
    altered[0] ^= 1;
    for input in [&bytes[1..], &altered, &[0; 4097]] {
        assert!(matches!(check(input), Err(SnapshotRefusal::WrongContent)));
    }
    let mut wrong = reference.clone();
    wrong.access_class = "other".into();
    assert!(matches!(
        ExactVectorManifest::from_json_text(&c, &wrong, bytes),
        Err(SnapshotRefusal::WrongContent)
    ));
    c.generation += 1;
    assert!(matches!(
        ExactVectorManifest::from_json_text(&c, reference, bytes),
        Err(SnapshotRefusal::WrongGeneration)
    ));
}

#[test]
fn paged_changes_require_current_complete_membership_and_specific_authority() {
    use crate::hosted_vector_search::snapshot::{
        ExactVectorChange as Change, PreparedPagedRevision,
    };
    use conduit_ai::VectorIndexResourceRefusal as R;
    let c = contract();
    let root = tempfile::tempdir().unwrap();
    let records = corpus();
    let manifest = ExactVectorManifest::prepare(&c, &records[1..3]).unwrap();
    let current = manifest.root().reference();
    let reads: Vec<_> = manifest
        .pages()
        .iter()
        .map(|r| storage(root.path(), "reader", false, r))
        .collect();
    let mut editor = grant();
    editor.authority = VectorIndexAuthority {
        query: false,
        insert: true,
        upsert: true,
        delete: true,
        maintain: false,
    };
    editor.authority_identity = "edit".into();
    let state = VectorIndexState::new(c.clone(), vec![editor.clone(), grant()]).unwrap();
    let handle = state.handle("edit").unwrap();
    let prepare = |reference, permission, token, change| {
        PreparedPagedRevision::prepare(
            &c,
            reference,
            &manifest,
            &reads,
            permission,
            token,
            "revision".into(),
            change,
        )
    };
    let remove = || Change::Delete("source/01");
    publish(root.path(), &c, &records[1..2]);
    assert!(matches!(
        prepare(current, editor.clone(), &handle, remove()),
        Err(SnapshotRefusal::Storage(_))
    ));
    publish(root.path(), &c, &records[2..3]);
    assert!(matches!(
        prepare(&manifest.pages()[0], editor.clone(), &handle, remove()),
        Err(SnapshotRefusal::WrongContent)
    ));
    let query = state.handle(&grant().authority_identity).unwrap();
    assert!(matches!(
        prepare(current, grant(), &query, remove()),
        Err(SnapshotRefusal::Resource(R::DeleteNotAuthorized))
    ));
    let mut stale = handle.clone();
    stale.generation -= 1;
    assert!(matches!(
        prepare(current, editor.clone(), &stale, remove()),
        Err(SnapshotRefusal::Resource(R::StaleGeneration))
    ));
    let mut corrected = records[1].clone();
    corrected.record.value = "corrected".into();
    let mut next = c.clone();
    next.generation += 1;
    for (change, expected) in [
        (Change::Insert(&records[0]), records[..3].to_vec()),
        (
            Change::Upsert(&corrected),
            vec![corrected.clone(), records[2].clone()],
        ),
        (remove(), records[2..3].to_vec()),
    ] {
        let candidate = prepare(current, editor.clone(), &handle, change).unwrap();
        let oracle = ExactVectorManifest::prepare(&next, &expected).unwrap();
        assert_eq!(candidate.predecessor(), current);
        assert_eq!(
            candidate.manifest().root().reference(),
            oracle.root().reference()
        );
        assert_eq!(candidate.pages().len(), oracle.pages().len());
        for (actual, wanted) in candidate.pages().iter().zip(oracle.pages()) {
            assert_eq!(actual.reference(), wanted);
        }
    }
}

#[path = "vector_page_interruption.rs"]
mod interruption;

#[path = "vector_page_removal.rs"]
mod removal;
