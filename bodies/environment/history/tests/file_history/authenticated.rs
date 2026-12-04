//! Attribution into the real Recorder Back and Linux effect with CPU admission fixtures.
//! This does not establish installed transport, producer acknowledgement or retirement.
use super::super::{common, fixture, Root};
use conduit_body::{
    current_member_payload_challenge_transcript, current_member_payload_transcript,
    verify_current_member_payload_challenge, AdmissionManager, AdmissionSigns, BodyId,
    BodyMembership, FederationPeer, IssuedCurrentMemberPayload, SpawnAdmissionProof,
    SpawnInvitationSecret,
};
use conduit_core::{HostAdvertisement, HostProfileId, OfferGeneration, PROTOCOL_VERSION};
use conduit_dht11_observation::{
    recording::{PreparedRecordingSnapshot, RecordingDisposition},
    recording_publication::RecordingSnapshotBack,
    ObservationContract,
};
use conduit_environment_history::PreparedCommittedHistoryFace;
use conduit_linux_snapshot_store::PreparedFileSnapshot;

#[test]
fn attributed_pending_chunk_commits_through_recorder_back_to_real_file() {
    let root = Root::prepare();
    let directory = root.directory();
    let contract = ObservationContract::prepare().unwrap();
    let context = common::context;
    let extent = PreparedRecordingSnapshot::content_bytes(context(), &contract, 2).unwrap();
    let (write, reference) = fixture::placement("boot/file-publisher", true, extent);
    let mut snapshot =
        PreparedRecordingSnapshot::prepare(context(), &contract, 2, &reference).unwrap();
    snapshot
        .append(1, 100, RecordingDisposition::CaptureTimeout, None)
        .unwrap();
    snapshot
        .append(3, 200, RecordingDisposition::Checksum, None)
        .unwrap();
    let pending = PreparedRecordingSnapshot::take_pending(&mut Some(snapshot)).unwrap();

    let body: BodyId = serde_json::from_str("\"fixture/recorder-body\"").unwrap();
    let mut manager = AdmissionManager::new(body.clone()).unwrap();
    let mut membership = BodyMembership::new(body).unwrap();
    let member_key = SpawnInvitationSecret::from_csprng_bytes([1; 32]).unwrap();
    let owner_key = SpawnInvitationSecret::from_csprng_bytes([2; 32]).unwrap();
    let advertisement = HostAdvertisement {
        declared_name: None,
        protocol_version: PROTOCOL_VERSION,
        host_id: context().host.clone(),
        boot_id: context().boot.clone(),
        offer_generation: OfferGeneration(1),
        profile: HostProfileId::from("fixture/producer"),
        bases: vec![],
        resources: vec![],
        capabilities: vec![],
        planner_capabilities: vec![],
    };
    let invitation = manager
        .issue_spawn_invitation(member_key, [8; 32], 1, 1000)
        .unwrap();
    let proof = SpawnAdmissionProof {
        invitation_id: invitation.invitation_id.clone(),
        body_id: invitation.body_id.clone(),
        host_id: advertisement.host_id.clone(),
        boot_id: advertisement.boot_id.clone(),
        nonce: invitation.nonce,
        signature: invitation.secret.sign(&invitation.signing_transcript(
            &advertisement.host_id,
            &advertisement.boot_id,
            advertisement.offer_generation,
        )),
    };
    let credential = manager
        .complete_spawn(
            &mut membership,
            &advertisement,
            &proof,
            2,
            AdmissionSigns {
                part_admitted: "fixture/part-sign".into(),
                host_attached: "fixture/host-sign".into(),
                candidate_admitted: "fixture/candidate-sign".into(),
            },
        )
        .unwrap();
    let member = || {
        manager
            .current_member_continuity(&membership, &credential.part_id, &advertisement)
            .unwrap()
    };
    let owner = FederationPeer {
        host_id: "host/owner".into(),
        boot_id: "boot/owner".into(),
        offer_generation: OfferGeneration(1),
        verifying_key: owner_key.verifying_key(),
    };
    let scope = pending.reference_scope();
    let issue = |nonce| {
        IssuedCurrentMemberPayload::issue(
            &member(),
            &owner,
            "environment/recording-chunk@1",
            4096,
            scope,
            nonce,
            10,
            100,
        )
        .unwrap()
    };
    let issued = issue([9; 32]);
    let owner_signature = owner_key.sign(&current_member_payload_challenge_transcript(
        issued.challenge(),
    ));
    verify_current_member_payload_challenge(issued.challenge(), &owner, &owner_signature, 20)
        .unwrap();
    let signature = invitation.secret.sign(
        &current_member_payload_transcript(issued.challenge(), pending.content().as_bytes())
            .unwrap(),
    );
    let mut replacement =
        PreparedRecordingSnapshot::prepare(context(), &contract, 2, &reference).unwrap();
    replacement
        .append(1, 101, RecordingDisposition::CaptureTimeout, None)
        .unwrap();
    replacement
        .append(3, 200, RecordingDisposition::Checksum, None)
        .unwrap();
    let replacement = PreparedRecordingSnapshot::take_pending(&mut Some(replacement)).unwrap();
    assert_eq!(replacement.content().len(), pending.content().len());
    assert_ne!(replacement.content(), pending.content());
    assert!(issued
        .authenticate(
            &member(),
            &owner,
            &scope,
            replacement.content().as_bytes(),
            &signature,
            20,
        )
        .is_err());
    assert_eq!(std::fs::read_dir(&root.path).unwrap().count(), 0);

    let issued = issue([10; 32]);
    let owner_signature = owner_key.sign(&current_member_payload_challenge_transcript(
        issued.challenge(),
    ));
    verify_current_member_payload_challenge(issued.challenge(), &owner, &owner_signature, 20)
        .unwrap();
    let signature = invitation.secret.sign(
        &current_member_payload_transcript(issued.challenge(), pending.content().as_bytes())
            .unwrap(),
    );
    let attributed = issued
        .authenticate(
            &member(),
            &owner,
            &scope,
            pending.content().as_bytes(),
            &signature,
            20,
        )
        .unwrap();
    let content = std::str::from_utf8(attributed.payload()).unwrap();
    let (back, observer) =
        RecordingSnapshotBack::prepare(context(), &contract, 2, &reference).unwrap();
    let observers = [observer.clone()];
    let mut history =
        PreparedCommittedHistoryFace::prepare(context(), &contract, &observers).unwrap();
    let mut operation = PreparedFileSnapshot::prepare(&directory, &write, &reference).unwrap();
    let encoded = reference.encode().unwrap();
    super::execute(back, &observer, content, &encoded, &mut history, |bytes| {
        operation.publish(&write.authority[0], bytes)
    })
    .unwrap();
    assert!(observer.committed_content_matches(pending.content().as_bytes()));
    assert_eq!(observer.encoded_reference(), pending.expected_reference());
    assert_eq!(history.recovered().samples, 2);
    let (read, read_reference) = fixture::placement("boot/file-reader-new", false, extent);
    assert_eq!(read_reference, reference);
    let reopened_directory = root.directory();
    let mut reopened =
        PreparedFileSnapshot::prepare(&reopened_directory, &read, &read_reference).unwrap();
    assert_eq!(
        reopened.read(&read.authority[0]).unwrap(),
        attributed.payload()
    );
}
