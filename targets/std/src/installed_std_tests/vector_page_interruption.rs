//! Process loss after publishing a correction page, before its manifest.
//! The owner selection remains an explicit input, never a directory scan.
use super::*;
use crate::hosted_vector_search::snapshot::{ExactVectorChange, PreparedPagedRevision};

#[test]
fn orphan_correction_cannot_replace_selected_history() {
    const CHILD: &str = "CONDUIT_TEST_INTERRUPTED_PAGE";
    let c = contract();
    let mut records = corpus();
    records.truncate(2);
    let original = ExactVectorManifest::prepare(&c, &records).unwrap();
    let current = original.root().reference();
    let mut correction = records[0].clone();
    correction.record.value = "corrected".into();
    let reads = |root: &Path, boot: &str, manifest: &ExactVectorManifest| {
        manifest
            .pages()
            .iter()
            .map(|r| storage(root, boot, false, r))
            .collect::<Vec<_>>()
    };
    if std::env::var_os(CHILD).is_some() {
        let root = Path::new(".");
        let mut editor = grant();
        editor.authority.query = false;
        editor.authority.upsert = true;
        editor.authority_identity = "correct".into();
        let handle = VectorIndexState::new(c.clone(), vec![editor.clone()])
            .unwrap()
            .handle("correct")
            .unwrap();
        let revision = PreparedPagedRevision::prepare(
            &c,
            current,
            &original,
            &reads(root, "before", &original),
            editor,
            &handle,
            "correction".into(),
            ExactVectorChange::Upsert(&correction),
        )
        .unwrap();
        let page = &revision.pages()[0];
        let (writer, gear) = storage(root, "before", true, page.reference());
        page.publish(&writer, &gear).unwrap();
        std::process::exit(73);
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for record in &records {
        publish(root, &c, std::slice::from_ref(record));
    }
    let (writer, gear) = storage(root, "original", true, current);
    original.root().publish(&writer, &gear).unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            std::thread::current().name().unwrap(),
            "--test-threads=1",
        ])
        .current_dir(root)
        .env(CHILD, "1")
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(73));

    let mut next = c.clone();
    next.generation += 1;
    records[0] = correction;
    let incomplete = ExactVectorManifest::prepare(&next, &records).unwrap();
    let (reader, gear) = storage(root, "after", false, incomplete.root().reference());
    assert!(matches!(
        ExactVectorManifest::read(&next, &reader, &gear),
        Err(SnapshotRefusal::Storage(
            crate::json_snapshot_file::JsonSnapshotFileRefusal::File(
                conduit_linux_snapshot_store::FileSnapshotRefusal::Missing
            )
        ))
    ));
    assert!(matches!(
        incomplete.reopen(
            "process/incomplete",
            next,
            grant(),
            &reads(root, "after", &incomplete)
        ),
        Err(SnapshotRefusal::Storage(_))
    ));
    let (reader, gear) = storage(root, "after", false, current);
    let recovered = ExactVectorManifest::read(&c, &reader, &gear).unwrap();
    let pages = reads(root, "after", &recovered);
    assert_eq!(
        recovered
            .sources_for_value(&c, current, &pages, "slot/0")
            .unwrap(),
        ["source/00", "source/01"]
    );
    assert!(recovered
        .sources_for_value(&c, current, &pages, "corrected")
        .unwrap()
        .is_empty());
    recovered
        .reopen("process/after", c, grant(), &pages)
        .unwrap();
}
