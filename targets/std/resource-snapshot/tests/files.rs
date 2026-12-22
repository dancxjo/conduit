#![cfg(target_os = "linux")]
use conduit_core::{self as c, AuthorityBinding};
use conduit_linux_snapshot_store::{FileSnapshotRefusal as E, PreparedFileSnapshot};
use conduit_resource_snapshot::{
    PreparedSnapshotRecord, SnapshotRefusal, MAXIMUM_RECORD_BYTES, PUBLISH_OPERATION,
    READ_OPERATION,
};
use std::{fs, path::PathBuf};
#[path = "../../../../architecture/plot/tests/common/allocation_probe.rs"]
mod allocation_probe;
#[path = "../../../../mechanisms/io/resource-snapshot/tests/support/fixture.rs"]
mod fixture;
#[global_allocator]
static ALLOCATOR: allocation_probe::Allocator = allocation_probe::Allocator;
#[path = "support/directory.rs"]
mod directory;
use directory::Root;
fn published_path(
    root: &Root,
    placement: &c::PlannedGear,
    reference: &c::BoundedResourceRef,
) -> PathBuf {
    let record = PreparedSnapshotRecord::prepare(placement, reference).unwrap();
    root.path
        .join(record.storage_key().strip_prefix("resource/").unwrap())
}
fn authority(placement: &c::PlannedGear) -> &AuthorityBinding {
    &placement.authority[0]
}
#[test]
fn publishes_and_reopens_an_exact_generation_under_new_boot_authority_without_play_allocations() {
    let root = Root::prepare();
    let (write, reference) = fixture::placement("boot/one", true, 2);
    {
        let directory = root.directory();
        let mut operation = PreparedFileSnapshot::prepare(&directory, &write, &reference).unwrap();
        let (result, memory) =
            allocation_probe::observe(|| operation.publish(authority(&write), b"[]"));
        result.unwrap();
        assert_eq!((memory.allocations, memory.reallocations), (0, 0));
        assert!(matches!(
            operation.publish(authority(&write), b"[]"),
            Err(E::AlreadyAttempted)
        ));
    }
    let (read, _) = fixture::placement("boot/two", false, 2);
    let directory = root.directory();
    let mut operation = PreparedFileSnapshot::prepare(&directory, &read, &reference).unwrap();
    let (_, memory) = allocation_probe::observe(|| {
        assert_eq!(operation.read(authority(&read)).unwrap(), b"[]");
    });
    assert_eq!((memory.allocations, memory.reallocations), (0, 0));
    assert_eq!(fs::read_dir(&root.path).unwrap().count(), 1);
}
#[test]
fn staged_generation_stays_private_until_publication() {
    let root = Root::prepare();
    let directory = root.directory();
    let (write, reference) = fixture::placement("boot/staging", true, 2);
    let (read, _) = fixture::placement("boot/reading", false, 2);
    let mut reader = PreparedFileSnapshot::prepare(&directory, &read, &reference).unwrap();
    let staged = {
        let mut writer = PreparedFileSnapshot::prepare(&directory, &write, &reference).unwrap();
        writer.stage(authority(&write), b"[]").unwrap()
    };
    assert!(matches!(reader.read(authority(&read)), Err(E::Missing)));
    assert_eq!(fs::read_dir(&root.path).unwrap().count(), 1);

    staged.publish().unwrap();
    assert_eq!(reader.read(authority(&read)).unwrap(), b"[]");
    assert_eq!(fs::read_dir(&root.path).unwrap().count(), 1);
}

#[test]
fn recovered_stage_requires_current_write_authority_and_exact_bytes() {
    let root = Root::prepare();
    let (original, reference) = fixture::placement("boot/original", true, 2);
    {
        let directory = root.directory();
        let mut writer = PreparedFileSnapshot::prepare(&directory, &original, &reference).unwrap();
        let _retained = writer.stage(authority(&original), b"[]").unwrap();
    }

    let directory = root.directory();
    let (current, _) = fixture::placement("boot/current", true, 2);
    let mut writer = PreparedFileSnapshot::prepare(&directory, &current, &reference).unwrap();
    assert!(matches!(
        writer.reconcile_publication(authority(&original), b"[]"),
        Err(E::Binding(SnapshotRefusal::StaleBoot))
    ));
    assert!(matches!(
        writer.reconcile_publication(authority(&current), b"{}"),
        Err(E::StagedRecordMismatch)
    ));
    let path = published_path(&root, &current, &reference);
    assert!(!path.exists());
    writer
        .reconcile_publication(authority(&current), b"[]")
        .unwrap();
    assert!(path.exists());
    let (read, _) = fixture::placement("boot/current", false, 2);
    let mut reader = PreparedFileSnapshot::prepare(&directory, &read, &reference).unwrap();
    assert_eq!(reader.read(authority(&read)).unwrap(), b"[]");
}

#[test]
fn reconciliation_finishes_linked_publication_without_removing_foreign_candidates() {
    let root = Root::prepare();
    let directory = root.directory();
    let (write, reference) = fixture::placement("boot/current", true, 2);
    let path = published_path(&root, &write, &reference);
    let pending = root.path.join(format!(
        ".pending-{}",
        path.file_name().unwrap().to_str().unwrap()
    ));
    {
        let mut writer = PreparedFileSnapshot::prepare(&directory, &write, &reference).unwrap();
        let _retained = writer.stage(authority(&write), b"[]").unwrap();
    }
    // Model interruption immediately after the non-replacing link.
    fs::hard_link(&pending, &path).unwrap();
    let mut writer = PreparedFileSnapshot::prepare(&directory, &write, &reference).unwrap();
    writer
        .reconcile_publication(authority(&write), b"[]")
        .unwrap();
    assert!(path.exists());
    assert!(!pending.exists());

    let mut reopened = PreparedFileSnapshot::prepare(&directory, &write, &reference).unwrap();
    reopened
        .reconcile_publication(authority(&write), b"[]")
        .unwrap();

    // Equal bytes in a different inode cannot establish custody of both names.
    fs::copy(&path, &pending).unwrap();
    let mut reopened = PreparedFileSnapshot::prepare(&directory, &write, &reference).unwrap();
    assert!(matches!(
        reopened.reconcile_publication(authority(&write), b"[]"),
        Err(E::StagedRecordMismatch)
    ));
    assert!(path.exists());
    assert!(pending.exists());
}

#[test]
fn wrong_authority_and_extent_refuse_before_filesystem_work_and_preserve_preparation() {
    let root = Root::prepare();
    let directory = root.directory();
    let (write, reference) = fixture::placement("boot/current", true, 2);
    let mut operation = PreparedFileSnapshot::prepare(&directory, &write, &reference).unwrap();
    let mut stale = authority(&write).clone();
    stale.boot_id = "boot/old".into();
    assert!(matches!(
        operation.publish(&stale, b"[]"),
        Err(E::Binding(SnapshotRefusal::StaleBoot))
    ));
    assert!(matches!(
        operation.publish(authority(&write), b"[0]"),
        Err(E::Binding(SnapshotRefusal::ContentExtent))
    ));
    assert_eq!(fs::read_dir(&root.path).unwrap().count(), 0);
    operation.publish(authority(&write), b"[]").unwrap();
    let (read, _) = fixture::placement("boot/current", false, 2);
    let mut reader = PreparedFileSnapshot::prepare(&directory, &read, &reference).unwrap();
    let mut stale = authority(&read).clone();
    stale.boot_id = "boot/old".into();
    assert!(matches!(
        reader.read(&stale),
        Err(E::Binding(SnapshotRefusal::StaleBoot))
    ));
    assert_eq!(reader.read(authority(&read)).unwrap(), b"[]");
}
#[test]
fn a_second_publication_never_replaces_the_committed_generation() {
    let root = Root::prepare();
    let directory = root.directory();
    let (write, reference) = fixture::placement("boot/current", true, 2);
    PreparedFileSnapshot::prepare(&directory, &write, &reference)
        .unwrap()
        .publish(authority(&write), b"[]")
        .unwrap();
    let path = published_path(&root, &write, &reference);
    let before = fs::read(&path).unwrap();
    let mut duplicate = PreparedFileSnapshot::prepare(&directory, &write, &reference).unwrap();
    assert!(matches!(
        duplicate.publish(authority(&write), b"{}"),
        Err(E::PublishedNameExists)
    ));
    assert_eq!(fs::read(path).unwrap(), before);
    assert_eq!(fs::read_dir(&root.path).unwrap().count(), 1);
    PreparedFileSnapshot::prepare(&directory, &write, &reference)
        .unwrap()
        .reconcile_publication(authority(&write), b"[]")
        .unwrap();
    assert!(matches!(
        duplicate.publish(authority(&write), b"{}"),
        Err(E::AlreadyAttempted)
    ));
}
#[test]
fn missing_symlink_oversized_and_corrupt_records_cannot_be_restored() {
    use std::os::unix::fs::symlink;
    let root = Root::prepare();
    let directory = root.directory();
    let (read, reference) = fixture::placement("boot/current", false, 2);
    let path = published_path(&root, &read, &reference);
    let mut operation = PreparedFileSnapshot::prepare(&directory, &read, &reference).unwrap();
    let mut stale = authority(&read).clone();
    stale.boot_id = "boot/old".into();
    // Authority refusal precedes even the missing-file observation.
    assert!(matches!(
        operation.read(&stale),
        Err(E::Binding(SnapshotRefusal::StaleBoot))
    ));
    assert!(matches!(operation.read(authority(&read)), Err(E::Missing)));
    symlink("/etc/passwd", &path).unwrap();
    assert!(operation.read(authority(&read)).is_err());
    fs::remove_file(&path).unwrap();
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let name = CString::new(path.as_os_str().as_bytes()).unwrap();
    // SAFETY: this is a terminated name inside the test's private directory.
    assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
    assert!(matches!(
        operation.read(authority(&read)),
        Err(E::InvalidFile)
    ));
    fs::remove_file(&path).unwrap();
    fs::write(&path, vec![0; MAXIMUM_RECORD_BYTES + 1]).unwrap();
    assert!(matches!(
        operation.read(authority(&read)),
        Err(E::InvalidFile)
    ));
    fs::write(&path, b"bad record").unwrap();
    assert!(matches!(
        operation.read(authority(&read)),
        Err(E::Binding(SnapshotRefusal::CorruptRecord))
    ));
}
#[test]
fn abandoned_candidate_is_explicit_and_never_silently_retried_or_deleted() {
    let root = Root::prepare();
    let directory = root.directory();
    let (write, reference) = fixture::placement("boot/current", true, 2);
    let path = published_path(&root, &write, &reference);
    let pending = root.path.join(format!(
        ".pending-{}",
        path.file_name().unwrap().to_str().unwrap()
    ));
    fs::write(&pending, b"abandoned").unwrap();
    let mut operation = PreparedFileSnapshot::prepare(&directory, &write, &reference).unwrap();
    assert!(matches!(
        operation.publish(authority(&write), b"[]"),
        Err(E::CandidateNameExists)
    ));
    assert!(matches!(
        operation.publish(authority(&write), b"[]"),
        Err(E::AlreadyAttempted)
    ));
    assert_eq!(fs::read(pending).unwrap(), b"abandoned");
    assert!(!path.exists());
}
#[test]
fn retained_directory_custody_survives_path_rename() {
    let mut root = Root::prepare();
    let directory = root.directory();
    let moved = root.path.with_extension("moved");
    fs::rename(&root.path, &moved).unwrap();
    root.path = moved;
    let (write, reference) = fixture::placement("boot/current", true, 2);
    PreparedFileSnapshot::prepare(&directory, &write, &reference)
        .unwrap()
        .publish(authority(&write), b"[]")
        .unwrap();
    assert!(published_path(&root, &write, &reference).exists());
}

#[test]
fn initialization_selection_reopens_only_with_independent_current_read_bindings() {
    let root = Root::prepare();
    let directory = root.directory();
    let (write, reference) = fixture::placement("boot/old", true, 2);
    PreparedFileSnapshot::prepare(&directory, &write, &reference)
        .unwrap()
        .publish(authority(&write), b"[]")
        .unwrap();
    let (mut read, _) = fixture::placement("boot/new", false, 2);
    read.resources[0]
        .content
        .as_mut()
        .unwrap()
        .contract
        .retention = c::ResourceRetention::Boot;
    assert!(matches!(
        PreparedFileSnapshot::prepare(&directory, &read, &reference),
        Err(E::Binding(SnapshotRefusal::UnsupportedLifetime))
    ));
    // Independent local fixtures fixed before presenting or modifying selection;
    // these literals are not a production authority-discovery mechanism.
    let original = c::AuthorityGrant {
        grant_id: format!("grant/{READ_OPERATION}").into(),
        contract_id: "authority/resource-snapshot@1".into(),
        host_call_contract_id: READ_OPERATION.into(),
        subject_kind: "resource/snapshot-read".into(),
        host_id: "snapshot-host".into(),
        boot_id: "boot/new".into(),
        capability_id: READ_OPERATION.into(),
    };
    let local = c::ResourceReferenceBinding {
        identity: reference.identity,
        version: reference.lifetime.version,
        content_profile: reference.content_profile.clone(),
        access_class: reference.access_class.clone(),
        handle: "local/selected-snapshot".into(),
        authority_contract: original.contract_id.clone(),
        authority_grant: original.grant_id.clone(),
        maximum_bytes: 2,
        maximum_items: Some(1),
        availability: c::ResourceReferenceAvailability::Available,
    };
    let selected = || conduit_resource_snapshot::SnapshotRecordSelection {
        host: &read.host_id,
        boot: &read.boot_id,
        kind: &read.kind_id,
        capability: &read.capability_id,
        binding: &read.resources[0],
        host_call: &read.host_calls[0],
        authority: &read.authority[0],
    };
    let mut reader = PreparedFileSnapshot::prepare_selected(
        &directory,
        selected(),
        &reference,
        &original,
        &local,
    )
    .unwrap();
    let (_, memory) =
        allocation_probe::observe(|| assert_eq!(reader.read(authority(&read)).unwrap(), b"[]"));
    assert_eq!((memory.allocations, memory.reallocations), (0, 0));
    let mut stale = original.clone();
    stale.boot_id = "boot/old".into();
    assert!(matches!(
        PreparedFileSnapshot::prepare_selected(&directory, selected(), &reference, &stale, &local),
        Err(E::Binding(SnapshotRefusal::StaleBoot))
    ));
    let mut lost = local.clone();
    lost.availability = c::ResourceReferenceAvailability::Lost;
    assert!(matches!(
        PreparedFileSnapshot::prepare_selected(
            &directory,
            selected(),
            &reference,
            &original,
            &lost
        ),
        Err(E::Binding(SnapshotRefusal::LocalReference(
            c::ResourceReferenceAccessRefusal::ResourceLost
        )))
    ));
    let mut foreign = local.clone();
    foreign.authority_grant = "grant/foreign".into();
    assert!(matches!(
        PreparedFileSnapshot::prepare_selected(
            &directory,
            selected(),
            &reference,
            &original,
            &foreign
        ),
        Err(E::Binding(SnapshotRefusal::AuthorityDenied))
    ));
    assert_eq!(fs::read_dir(&root.path).unwrap().count(), 1);
}
