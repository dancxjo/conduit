//! Selected IMAGE and production BodyKernel with fixture producer identities.
//! This does not authenticate a member or prove an installed producer Line.
#![cfg(target_os = "linux")]
#[allow(dead_code)] // Shared fixture module is also used by the generic residence proof.
#[path = "body_residence/allocation.rs"]
mod allocation;
#[allow(dead_code)] // Shared fixture module is also used by the generic residence proof.
#[path = "body_residence/body.rs"]
mod body;
#[allow(dead_code)] // Shared fixture module is also used by the generic residence proof.
#[path = "body_residence/execution.rs"]
mod execution;
#[allow(dead_code)] // Shared fixture module is also used by the generic residence proof.
#[path = "body_residence/host.rs"]
mod host;
#[allow(dead_code)] // Shared fixture module is also used by the generic residence proof.
#[path = "body_residence/residence.rs"]
mod residence;
#[allow(dead_code)] // Shared fixture module is also used by the generic residence proof.
#[path = "body_residence/source.rs"]
mod source;
use conduit_core::*;
use conduit_dht11_observation::{
    recording::{PreparedRecordingSnapshot, RecordingContext, RecordingDisposition},
    ObservationContract,
};
use std::{fs::File, sync::Arc};

#[test]
fn selected_recording_image_commits_exact_content_and_retains_observer() {
    run(false, false);
}

#[test]
fn selected_recording_image_refuses_foreign_producer_before_file_effect() {
    run(true, false);
}

#[test]
fn selected_recording_image_precancel_does_not_start_or_publish() {
    run(false, true);
}

fn run(foreign: bool, precancel: bool) {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("snapshots")).unwrap();
    std::fs::create_dir(root.path().join("state")).unwrap();
    let host: HostId = "host/producer".into();
    let boot: BootId = "boot/producer".into();
    let plan: PlanId = "plan/producer".into();
    let play: ActivePlayId = "play/producer".into();
    let context = || RecordingContext {
        host: &host,
        boot: &boot,
        plan: &plan,
        play: &play,
    };
    let contract = ObservationContract::prepare().unwrap();
    let extent = PreparedRecordingSnapshot::content_bytes(context(), &contract, 1).unwrap();
    let reference = BoundedResourceRef {
        identity: ResourceSemanticIdentity::from_digest([61; 32]),
        content_profile: conduit_web::JSON_TEXT_INFO_ID.into(),
        access_class: conduit_std_offers::JSON_SNAPSHOT_ACCESS_CLASS.into(),
        extent: ResourceExtent {
            bytes: extent as u64,
            items: Some(1),
        },
        lifetime: ResourceLifetime {
            version: ResourceVersionIdentity::from_digest([11; 32]),
            expires_at: None,
        },
    };
    let generic = residence::selected(
        &root.path().join("snapshots"),
        "boot/owner",
        reference.clone(),
        false,
    );
    let mut authority = generic.authority().clone();
    authority.subject_kind = conduit_semantic_catalog::ENVIRONMENT_RECORDING_PUBLISH_KIND.into();
    authority.capability_id = "std/file-environment-recording-publish@1".into();
    let selection = Arc::new(
        conduit_std_host::json_snapshot_file::SelectedJsonSnapshotResidence::prepare(
            File::open(root.path().join("snapshots")).unwrap(),
            reference.clone(),
            authority,
            generic.local_reference().clone(),
        )
        .unwrap(),
    );
    let producer = Arc::new(
        conduit_std_host::RecordingSelection::new(
            host.clone(),
            boot.clone(),
            plan.clone(),
            play.clone(),
            ObservationContract::prepare().unwrap(),
            1,
        )
        .unwrap(),
    );
    let compiled = source::compile_recording(&reference);
    let (mut owner, selection) =
        host::initialize_recording(&compiled, root.path(), "boot/owner", selection, producer)
            .unwrap();
    let selection = selection.unwrap();
    let owner_identity = owner.prepare_startup_owner_identity().unwrap();
    let planned = body::plan(&compiled, owner.advertisement(), Some(&selection));
    let session = body::session(planned, None, 1, "recording");
    let mut snapshot =
        PreparedRecordingSnapshot::prepare(context(), &contract, 1, &reference).unwrap();
    snapshot
        .append(1, 12, RecordingDisposition::CaptureTimeout, None)
        .unwrap();
    let content = snapshot.seal().unwrap().as_bytes();
    let mut input = content.to_vec();
    if foreign {
        let host_field = b"\"host\":\"";
        let at = input
            .windows(host_field.len())
            .position(|part| part == host_field)
            .unwrap()
            + host_field.len();
        input[at] = if input[at] == b'6' { b'7' } else { b'6' };
    }
    let result = execution::run(
        &mut owner,
        &session,
        &root.path().join("state"),
        Some(&selection),
        &[execution::input(&input)],
        2,
        2,
        precancel,
    );
    if precancel {
        let error = result
            .report
            .err()
            .expect("pre-cancellation must refuse before Started");
        assert!(error.contains("cancelled before preparation"), "{error}");
        assert!(!result.started);
        assert!(!result.timer.started());
        assert!(std::fs::read_dir(root.path().join("snapshots"))
            .unwrap()
            .next()
            .is_none());
        return;
    }
    let report = result.report.unwrap();
    let encoded = reference.encode().unwrap();
    if foreign {
        assert!(
            matches!(report.report().terminal, TerminalDisposition::Failed { .. }),
            "{:?}",
            report.report()
        );
        assert!(report.recording_commit_matches(&encoded, content).is_none());
        assert!(std::fs::read_dir(root.path().join("snapshots"))
            .unwrap()
            .next()
            .is_none());
        result.timer.assert_no_play_allocation();
        return;
    }
    assert!(
        !matches!(report.report().terminal, TerminalDisposition::Failed { .. }),
        "{:?}",
        report.report()
    );
    let committed = owner_identity
        .recording_commit_matches(&report, &encoded, content)
        .expect("committed exact recording owned by this IMAGE");
    let other_root = tempfile::tempdir().unwrap();
    std::fs::create_dir(other_root.path().join("state")).unwrap();
    let other_source = source::compile(None);
    let (other_host, _) =
        host::initialize(&other_source, other_root.path(), "boot/owner", None).unwrap();
    let other_identity = other_host.prepare_startup_owner_identity().unwrap();
    assert_eq!(other_identity.peer().host_id, owner_identity.peer().host_id);
    assert_eq!(other_identity.peer().boot_id, owner_identity.peer().boot_id);
    assert!(other_identity
        .recording_commit_matches(&report, &encoded, content)
        .is_none());
    assert_eq!(
        (
            committed.first_sequence,
            committed.last_sequence,
            committed.samples
        ),
        (1, 1, 1)
    );
    let mut changed = content.to_vec();
    changed[0] ^= 1;
    assert!(report
        .recording_commit_matches(&encoded, &changed)
        .is_none());
    result.timer.assert_no_play_allocation();
}
