//! Real anonymous candidates and linkat. Faults injected at the production
//! single-write/check boundaries. No ambient files or disk exhaustion.
use super::*;
use std::{cell::Cell, fs, sync::Barrier};
fn empty(dir: &std::path::Path) {
    assert_eq!(fs::read_dir(dir).unwrap().count(), 0);
}

#[test]
fn short_full_and_cancelled_stages_leave_no_visible_entry() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = File::open(tmp.path()).unwrap();
    let linked = AtomicBool::new(false);
    let write = |file: &mut File, data: &[u8]| {
        let n = file.write(&data[..2])?;
        empty(tmp.path());
        Ok(n)
    };
    assert_eq!(
        publish(&dir, c"target", b"draft", || Ok(()), write, &linked).unwrap_err(),
        ShortWrite
    );
    empty(tmp.path());
    let full = |_: &mut File, _: &[u8]| Err(std::io::Error::from_raw_os_error(libc::ENOSPC));
    assert_eq!(
        publish(&dir, c"target", b"draft", || Ok(()), full, &linked).unwrap_err(),
        WriteFailed(std::io::ErrorKind::StorageFull)
    );
    empty(tmp.path());
    let staged = Cell::new(false);
    let check = || {
        if staged.replace(true) {
            Err(Cancelled)
        } else {
            Ok(())
        }
    };
    assert_eq!(
        publish(&dir, c"target", b"draft", check, write_once, &linked).unwrap_err(),
        Cancelled
    );
    assert!(!linked.load(Ordering::Acquire));
    empty(tmp.path());
    println!("real anonymous short stage, injected ENOSPC, stop after candidate sync: empty directory, no publication");
}

#[test]
fn concurrent_atomic_links_have_one_complete_winner() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = File::open(tmp.path()).unwrap();
    let barrier = Barrier::new(2);
    let race = |bytes: &[u8]| {
        let linked = AtomicBool::new(false);
        barrier.wait();
        let outcome = publish(&dir, c"chosen", bytes, || Ok(()), write_once, &linked);
        assert_eq!(outcome.is_ok(), linked.load(Ordering::Acquire));
        outcome.map(|_| bytes.to_vec())
    };
    let (one, two) = std::thread::scope(|scope| {
        let first = scope.spawn(|| race(b"first complete draft"));
        let second = race(b"another candidate");
        (first.join().unwrap(), second)
    });
    let winner = match (one, two) {
        (Ok(bytes), Err(Exists)) | (Err(Exists), Ok(bytes)) => bytes,
        outcomes => panic!("{outcomes:?}"),
    };
    assert_eq!(fs::read(tmp.path().join("chosen")).unwrap(), winner);
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    println!("two independent candidate files, one complete winner {winner:?}, other EEXIST");
}

#[test]
fn late_symlink_is_never_followed_or_replaced() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("dir");
    fs::create_dir(&root).unwrap();
    let outside = tmp.path().join("outside");
    fs::write(&outside, b"private").unwrap();
    let dir = File::open(&root).unwrap();
    let linked = AtomicBool::new(false);
    let write = |file: &mut File, data: &[u8]| {
        std::os::unix::fs::symlink(&outside, root.join("target"))?;
        write_once(file, data)
    };
    assert_eq!(
        publish(&dir, c"target", b"new", || Ok(()), write, &linked).unwrap_err(),
        Exists
    );
    assert_eq!(fs::read_link(root.join("target")).unwrap(), outside);
    assert_eq!(fs::read(outside).unwrap(), b"private");
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
}

#[test]
fn linked_but_directory_sync_failed_is_never_a_success() {
    use std::os::unix::fs::OpenOptionsExt;
    let tmp = tempfile::tempdir().unwrap();
    // Deliberately bypass the owner rejection for this primitive-only test.
    let dir = File::options()
        .read(true)
        .custom_flags(libc::O_PATH)
        .open(tmp.path())
        .unwrap();
    let linked = AtomicBool::new(false);
    assert_eq!(
        publish(&dir, c"target", b"whole", || Ok(()), write_once, &linked).unwrap_err(),
        PublishedUnconfirmed
    );
    assert!(linked.load(Ordering::Acquire));
    assert_eq!(fs::read(tmp.path().join("target")).unwrap(), b"whole");
}
