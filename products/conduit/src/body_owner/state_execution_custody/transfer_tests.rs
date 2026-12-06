use super::*;
use crate::durable_host::fresh_identity;
use serde_json::json;

struct Fixture {
    root: std::path::PathBuf,
    old: Index,
    new: Index,
    transfer: Transfer,
}

impl Fixture {
    fn staged() -> Self {
        let root = std::env::temp_dir().join(fresh_identity("execution-transfer", "restart"));
        fs::create_dir_all(root.join("body")).unwrap();
        for ordinal in 1..=3 {
            let outcome = json!({"body_id": "body", "ordinal": ordinal});
            let prepared = prepare(&root, "host", "body", Some(&outcome)).unwrap();
            commit(&root, &prepared, "host", "body").unwrap();
        }
        let old = index(&root, "host", "body", false).unwrap();
        let (receipt, bytes) = archive::prepare(&root, &old, 2).unwrap();
        let new = next_index(old.clone(), &receipt, &old.history[..2]).unwrap();
        let transfer = Transfer {
            schema: SCHEMA.into(),
            before: old.sha256.clone(),
            after: new.sha256.clone(),
            archive: receipt,
        };
        write_bytes_atomic(&staging_path(&root), &bytes).unwrap();
        Self {
            root,
            old,
            new,
            transfer,
        }
    }

    fn journal(&self) {
        let bytes = serde_json::to_vec(&self.transfer).unwrap();
        write_bytes_atomic(&journal_path(&self.root), &bytes).unwrap();
    }

    fn replay(&self) -> Result<(), String> {
        recover_transfer(&self.root, "host", "body")
    }

    fn verify_committed(&self) {
        let actual = index(&self.root, "host", "body", false).unwrap();
        assert_eq!(actual.sha256, self.new.sha256);
        assert_eq!(actual.last_execution, self.old.last_execution);
        for digest in &self.old.history[..2] {
            assert!(!path(&self.root, digest).exists());
        }
        let archive = archive_path(&self.root, &self.transfer.archive);
        assert_eq!(
            archive::read(&archive, &self.transfer.archive, "host", "body").unwrap(),
            self.old.history[..2]
        );
        assert!(!journal_path(&self.root).exists());
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn staged_archive_does_not_retire_before_the_journal_is_durable() {
    let f = Fixture::staged();
    f.replay().unwrap();
    verify_history(&f.root, &f.old).unwrap();
    f.journal();
    f.replay().unwrap();
    f.verify_committed();
    let destination = archive_path(&f.root, &f.transfer.archive);
    fs::write(destination, b"corrupt").unwrap();
    assert!(history(&f.root, "host", "body").is_err());
}

#[test]
fn selected_archive_replays_after_partial_retirement_and_refuses_corruption() {
    let f = Fixture::staged();
    f.journal();
    let destination = archive_path(&f.root, &f.transfer.archive);
    fs::rename(staging_path(&f.root), &destination).unwrap();
    write_index(&f.root, &f.new).unwrap();
    fs::remove_file(path(&f.root, &f.old.history[0])).unwrap();
    let exact = fs::read(&destination).unwrap();
    fs::write(&destination, b"corrupt").unwrap();
    assert!(f.replay().is_err());
    assert!(path(&f.root, &f.old.history[1]).exists());
    assert!(journal_path(&f.root).exists());
    fs::write(&destination, exact).unwrap();
    f.replay().unwrap();
    f.replay().unwrap();
    f.verify_committed();
}

#[test]
fn exact_receipt_lookup_covers_retired_custody_without_expanding_live_history() {
    let f = Fixture::staged();
    f.journal();
    f.replay().unwrap();
    f.verify_committed();

    let live = history(&f.root, "host", "body").unwrap();
    assert_eq!(live["receipts"], json!([{"body_id": "body", "ordinal": 3}]));
    for ordinal in 1..=3 {
        assert_eq!(
            find_receipt(&f.root, "host", "body", |value| value["ordinal"] == ordinal).unwrap(),
            Some(json!({"body_id": "body", "ordinal": ordinal}))
        );
    }
    assert_eq!(
        find_receipt(&f.root, "host", "body", |value| value["ordinal"] == 4).unwrap(),
        None
    );
    assert!(find_receipt(&f.root, "host", "body", |value| value["ordinal"] != 2).is_err());

    fs::write(archive_path(&f.root, &f.transfer.archive), b"corrupt").unwrap();
    assert!(find_receipt(&f.root, "host", "body", |value| value["ordinal"] == 3).is_err());
}
