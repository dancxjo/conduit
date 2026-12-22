//! Synthetic inventory maintenance. Selecting a successor excludes the
//! removed records from search, without claiming erasure of old files.
use super::*;
use crate::hosted_vector_search::snapshot::{ExactVectorChange, PreparedPagedRevision};

fn pages(
    root: &Path,
    manifest: &ExactVectorManifest,
) -> Vec<(SelectedJsonSnapshotResidence, PlannedGear)> {
    manifest
        .pages()
        .iter()
        .map(|r| storage(root, "read", false, r))
        .collect()
}

fn remove_slot(root: &Path) {
    let mut c = contract();
    let records = corpus();
    let initial = ExactVectorManifest::prepare(&c, &records[..4]).unwrap();
    for record in &records[..4] {
        publish(root, &c, std::slice::from_ref(record));
    }
    let mut current = initial.root().reference().clone();
    let (writer, gear) = storage(root, "initial", true, &current);
    initial.root().publish(&writer, &gear).unwrap();
    let sources = initial
        .sources_for_value(&c, &current, &pages(root, &initial), "slot/0")
        .unwrap();
    assert_eq!(sources, ["source/00", "source/01", "source/02"]);
    let mut permission = grant();
    permission.authority.query = false;
    permission.authority.delete = true;
    permission.authority_identity = "remove".into();
    for source in sources {
        let (reader, gear) = storage(root, "read", false, &current);
        let manifest = ExactVectorManifest::read(&c, &reader, &gear).unwrap();
        let handle = VectorIndexState::new(c.clone(), vec![permission.clone()])
            .unwrap()
            .handle("remove")
            .unwrap();
        let revision = PreparedPagedRevision::prepare(
            &c,
            &current,
            &manifest,
            &pages(root, &manifest),
            permission.clone(),
            &handle,
            format!("remove/{source}"),
            ExactVectorChange::Delete(&source),
        )
        .unwrap();
        for item in revision
            .pages()
            .iter()
            .chain(std::iter::once(revision.manifest().root()))
        {
            let (writer, gear) = storage(root, "remove", true, item.reference());
            item.publish(&writer, &gear).unwrap();
        }
        c.generation = revision.proposed_mutation().generation;
        current = revision.manifest().root().reference().clone();
    }
    assert_eq!(
        &current,
        ExactVectorManifest::prepare(&c, &records[3..4])
            .unwrap()
            .root()
            .reference()
    );
}

#[test]
fn fresh_search_excludes_every_removed_sample_and_preserves_other_sources() {
    const CHILD: &str = "CONDUIT_TEST_REMOVE_SLOT";
    if std::env::var_os(CHILD).is_some() {
        remove_slot(Path::new("."));
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            std::thread::current().name().unwrap(),
            "--test-threads=1",
        ])
        .current_dir(root)
        .env(CHILD, "1")
        .output()
        .unwrap();
    assert!(
        output.status.success()
            && String::from_utf8_lossy(&output.stdout).contains("1 passed; 0 failed"),
        "{output:?}"
    );

    let records = corpus();
    let mut c = contract();
    let query = conduit_ai::SimilarityQuery {
        embedding: records[0].record.embedding.clone(),
        metric: SimilarityMetric::CosineSimilarity,
        top_k: 4,
        threshold: None,
        filters: conduit_ai::MetadataFilters::from_values(vec![]).unwrap(),
        temporal_intent: None,
    };
    let search = |c: &VectorIndexContract, expected: &[_]| {
        let oracle = ExactVectorManifest::prepare(c, expected).unwrap();
        let (reader, gear) = storage(root, "fresh", false, oracle.root().reference());
        let manifest = ExactVectorManifest::read(c, &reader, &gear).unwrap();
        let reads = pages(root, &manifest);
        let (adapter, lookup) = manifest
            .reopen("fresh/search", c.clone(), grant(), &reads)
            .unwrap();
        let result = gallery_play::search(
            adapter,
            serde_json::to_vec(&query).unwrap(),
            c.bounds.maximum_results,
        );
        (result, lookup, manifest)
    };
    let (old, _, _) = search(&c, &records[..4]);
    assert_eq!(old.hits[0].source_identity, "source/00");
    c.generation += 3;
    let (fresh, lookup, manifest) = search(&c, &records[3..4]);
    assert!(manifest
        .sources_for_value(
            &c,
            manifest.root().reference(),
            &pages(root, &manifest),
            "slot/0"
        )
        .unwrap()
        .is_empty());
    assert_eq!(fresh.candidate_count, 1);
    assert_eq!(fresh.hits.len(), 1);
    assert!(matches!(
        lookup.locate(&old.hits[0]),
        Err(SnapshotRefusal::WrongGeneration)
    ));
    let hit = &fresh.hits[0];
    assert_eq!(hit.source_identity, "source/03");
    let page = lookup.locate(hit).unwrap();
    let (reader, gear) = storage(root, "fetch", false, page);
    assert_eq!(
        ExactVectorSnapshot::fetch_source(&c, page, hit, &reader, &gear)
            .unwrap()
            .value,
        "slot/1"
    );
}
