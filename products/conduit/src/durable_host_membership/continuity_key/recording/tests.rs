//! Installed local key/pin custody with synthetic pending input; no transport or ACK.
use super::*;
use crate::durable_host::membership::continuity_key::tests::{complete, fixture};
use conduit_body::FederationPeer;
use conduit_core::{
    ActivePlayId, BoundedResourceRef, OfferGeneration, PlanId, ResourceExtent, ResourceLifetime,
    ResourceSemanticIdentity, ResourceVersionIdentity,
};
use conduit_dht11_observation::{
    recording::{PreparedRecordingSnapshot, RecordingDisposition},
    ObservationContract,
};

#[test]
fn installed_member_signs_exact_pending_for_its_independently_selected_owner() {
    let f = fixture();
    complete(&f).unwrap();
    let credential = &f.receipt.credential;
    let actual = &f.receipt.host_advertisement;
    let owner_key = SpawnInvitationSecret::from_csprng_bytes([2; 32]).unwrap();
    let owner = FederationPeer {
        host_id: "host/owner".into(),
        boot_id: "boot/owner".into(),
        offer_generation: OfferGeneration(1),
        verifying_key: owner_key.verifying_key(),
    };
    let pin = serde_json::json!({
        "schema":"conduit.body/member-contact@1", "body_id":credential.body_id,
        "part_id":credential.part_id, "host_id":credential.host_id, "owner":owner,
        "reachability":"wss://192.0.2.1:443", "authentication":{
            "server_identity":"192.0.2.1", "transport_binding_sha256":vec![1u8; 32]
        }, "reconnect_after_millis":1000, "attempt_timeout_millis":1000, "maximum_attempts":1
    });
    crate::durable_host::write_json_atomic(&f.root.join("body/member-contact.json"), &pin).unwrap();
    let plan: PlanId = "plan/selected".into();
    let play: ActivePlayId = "play/selected".into();
    let context = || RecordingContext {
        host: &actual.host_id,
        boot: &actual.boot_id,
        plan: &plan,
        play: &play,
    };
    let contract = ObservationContract::prepare().unwrap();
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
    let pending = PreparedRecordingSnapshot::take_pending(&mut Some(snapshot)).unwrap();
    let challenge = CurrentMemberPayloadChallenge {
        body_id: credential.body_id.clone(),
        part_id: credential.part_id.clone(),
        member: FederationPeer {
            host_id: actual.host_id.clone(),
            boot_id: actual.boot_id.clone(),
            offer_generation: actual.offer_generation,
            verifying_key: f.verifying_key(),
        },
        receiver: owner,
        payload_contract: CONTRACT.into(),
        maximum_payload_bytes: 4096,
        selected_scope: pending.reference_scope(),
        nonce: [9; 32],
        issued_at_millis: 10,
        expires_at_millis: 110,
    };
    let owner_signature = owner_key.sign(
        &conduit_body::current_member_payload_challenge_transcript(&challenge),
    );
    let sign = |c: &CurrentMemberPayloadChallenge, now| {
        sign_pending_recording(
            &f.root,
            credential,
            actual,
            context(),
            &pending,
            c,
            &owner_signature,
            now,
        )
    };
    let signature = sign(&challenge, 20).unwrap();
    let digest =
        conduit_body::current_member_payload_transcript(&challenge, pending.content().as_bytes())
            .unwrap();
    assert_eq!(
        signature,
        SpawnInvitationSecret::from_csprng_bytes([7; 32])
            .unwrap()
            .sign(&digest)
    );
    for change in 0..10 {
        let mut wrong = challenge.clone();
        match change {
            0 => wrong.receiver.boot_id = "boot/other".into(),
            1 => wrong.receiver.verifying_key = [6; 32],
            2 => wrong.member.boot_id = "boot/other".into(),
            3 => wrong.member.offer_generation.0 += 1,
            4 => wrong.member.verifying_key = [5; 32],
            5 => wrong.payload_contract = "other/contract@1".into(),
            6 => wrong.selected_scope = [5; 32],
            7 => wrong.nonce = [0; 32],
            8 => wrong.maximum_payload_bytes = 4097,
            _ => wrong.expires_at_millis = 70_000,
        }
        assert!(sign(&wrong, 20).is_err(), "change {change}");
    }
    assert!(sign(&challenge, 110).is_err());
    assert!(sign_pending_recording(
        &f.root,
        credential,
        actual,
        context(),
        &pending,
        &challenge,
        &[0; 64],
        20
    )
    .is_err());
    let changed_plan: PlanId = "plan/other".into();
    let wrong_context = RecordingContext {
        host: &actual.host_id,
        boot: &actual.boot_id,
        plan: &changed_plan,
        play: &play,
    };
    assert!(sign_pending_recording(
        &f.root,
        credential,
        actual,
        wrong_context,
        &pending,
        &challenge,
        &owner_signature,
        20
    )
    .is_err());
    std::fs::remove_file(f.root.join("body/member-contact.json")).unwrap();
    assert!(sign(&challenge, 20).is_err());
    assert!(!pending.content().is_empty());
}
