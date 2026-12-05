//! Recording input attribution with real admission and snapshot content.
//! No transport, durable commit, owner acknowledgement or producer retirement.
use conduit_body::{
    current_member_payload_transcript, AdmissionManager, AdmissionSigns, BodyId, BodyMembership,
    FederationPeer, IssuedCurrentMemberPayload, SpawnAdmissionProof, SpawnInvitationSecret,
};
use conduit_core::{
    ActivePlayId, BoundedResourceRef, HostAdvertisement, HostProfileId, OfferGeneration, PlanId,
    ResourceExtent, ResourceLifetime, ResourceSemanticIdentity, ResourceVersionIdentity,
    PROTOCOL_VERSION,
};
use conduit_dht11_observation::{
    recording::{
        recording_reference_scope, PreparedRecordingSnapshot, RecordingContext,
        RecordingDisposition,
    },
    ObservationContract,
};

#[test]
fn current_member_signature_binds_exact_snapshot_bytes_and_selected_reference() {
    let body_id: BodyId = serde_json::from_str("\"fixture/body\"").unwrap();
    let mut manager = AdmissionManager::new(body_id.clone()).unwrap();
    let mut membership = BodyMembership::new(body_id).unwrap();
    let member_key = SpawnInvitationSecret::from_csprng_bytes([1; 32]).unwrap();
    let owner_key = SpawnInvitationSecret::from_csprng_bytes([2; 32]).unwrap();
    let advertisement = HostAdvertisement {
        declared_name: None,
        protocol_version: PROTOCOL_VERSION,
        host_id: "host/producer".into(),
        boot_id: "boot/producer".into(),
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
    let contract = ObservationContract::prepare().unwrap();
    let plan: PlanId = "plan/producer".into();
    let play: ActivePlayId = "play/producer".into();
    let context = || RecordingContext {
        host: &advertisement.host_id,
        boot: &advertisement.boot_id,
        plan: &plan,
        play: &play,
    };
    let extent = PreparedRecordingSnapshot::content_bytes(context(), &contract, 1).unwrap();
    let reference = BoundedResourceRef {
        identity: ResourceSemanticIdentity::from_digest([3; 32]),
        content_profile: "text/json-utf8@1".into(),
        access_class: "resource/snapshot@1".into(),
        extent: ResourceExtent {
            bytes: extent as u64,
            items: Some(1),
        },
        lifetime: ResourceLifetime {
            version: ResourceVersionIdentity::from_digest([4; 32]),
            expires_at: None,
        },
    };
    let mut snapshot =
        PreparedRecordingSnapshot::prepare(context(), &contract, 1, &reference).unwrap();
    snapshot
        .append(1, 10, RecordingDisposition::CaptureTimeout, None)
        .unwrap();
    let mut producer_slot = Some(snapshot);
    let pending = PreparedRecordingSnapshot::take_pending(&mut producer_slot).unwrap();
    assert!(producer_slot.is_none());
    let scope = pending.reference_scope();
    assert_eq!(scope, recording_reference_scope(&reference).unwrap());
    let bytes = pending.content().as_bytes().to_vec();
    let slot = || {
        IssuedCurrentMemberPayload::issue(
            &member(),
            &owner,
            "environment/recording-chunk@1",
            4096,
            scope,
            [9; 32],
            [12; 32],
            10,
            100,
        )
        .unwrap()
    };
    let issued = slot();
    let signature = invitation
        .secret
        .sign(&current_member_payload_transcript(issued.challenge(), &bytes).unwrap());
    assert_eq!(
        issued
            .authenticate(&member(), &owner, &scope, &bytes, &signature, 20)
            .unwrap()
            .payload(),
        bytes
    );

    let mut other_snapshot =
        PreparedRecordingSnapshot::prepare(context(), &contract, 1, &reference).unwrap();
    other_snapshot
        .append(1, 11, RecordingDisposition::CaptureTimeout, None)
        .unwrap();
    let mut other_slot = Some(other_snapshot);
    let other_pending = PreparedRecordingSnapshot::take_pending(&mut other_slot).unwrap();
    let changed = other_pending.content().as_bytes().to_vec();
    assert_eq!(changed.len(), bytes.len());
    assert_ne!(changed, bytes);
    let issued = slot();
    let signature = invitation
        .secret
        .sign(&current_member_payload_transcript(issued.challenge(), &bytes).unwrap());
    assert!(issued
        .authenticate(&member(), &owner, &scope, &changed, &signature, 20)
        .is_err());
    let mut other_reference = reference.clone();
    other_reference.lifetime.version = ResourceVersionIdentity::from_digest([5; 32]);
    let other_scope = recording_reference_scope(&other_reference).unwrap();
    let issued = slot();
    let signature = invitation
        .secret
        .sign(&current_member_payload_transcript(issued.challenge(), &bytes).unwrap());
    assert!(issued
        .authenticate(&member(), &owner, &other_scope, &bytes, &signature, 20)
        .is_err());
}
