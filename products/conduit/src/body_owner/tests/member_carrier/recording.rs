//! Owner authentication with real admission and a selected-reference fixture.
//! The Host is not initialized for this selection; no storage or ACK claim.
use super::*;
use conduit_core::*;
use conduit_dht11_observation::{
    recording::{PreparedRecordingSnapshot, RecordingContext, RecordingDisposition},
    ObservationContract,
};
use conduit_std_host::json_snapshot_file::SelectedJsonSnapshotResidence;

#[test]
fn selected_member_recording_authenticates_once_and_refusal_preserves_carrier() {
    let (mut owner, root) = owner_fixture();
    owner.prepare_current_member_carrier_receiver().unwrap();
    let (credential, key, ad) = admit_with_key(&mut owner, &root, "host/recording");
    let (carrier, _) = begin(&mut owner, &credential, &ad);
    owner
        .complete_current_member_carrier(&carrier, signature(&carrier, &key))
        .unwrap();
    let plan: PlanId = "plan/producer".into();
    let play: ActivePlayId = "play/producer".into();
    let context = || RecordingContext {
        host: &ad.host_id,
        boot: &ad.boot_id,
        plan: &plan,
        play: &play,
    };
    let contract = ObservationContract::prepare().unwrap();
    let extent = PreparedRecordingSnapshot::content_bytes(context(), &contract, 1).unwrap();
    let reference = BoundedResourceRef {
        identity: ResourceSemanticIdentity::from_digest([21; 32]),
        content_profile: "text/json-utf8@1".into(),
        access_class: "resource/snapshot@1".into(),
        extent: ResourceExtent {
            bytes: extent as u64,
            items: Some(1),
        },
        lifetime: ResourceLifetime {
            version: ResourceVersionIdentity::from_digest([22; 32]),
            expires_at: None,
        },
    };
    let mut snapshot =
        PreparedRecordingSnapshot::prepare(context(), &contract, 1, &reference).unwrap();
    snapshot
        .append(1, 10, RecordingDisposition::CaptureTimeout, None)
        .unwrap();
    let pending = PreparedRecordingSnapshot::take_pending(&mut Some(snapshot)).unwrap();
    let owner_ad = owner.host.advertisement().clone();
    let grant = AuthorityGrant {
        grant_id: "fixture/recording-grant".into(),
        contract_id: conduit_std_offers::JSON_SNAPSHOT_AUTHORITY.into(),
        host_call_contract_id: conduit_std_offers::JSON_SNAPSHOT_PUBLISH_CALL.into(),
        subject_kind: conduit_semantic_catalog::SNAPSHOT_PUBLISH_KIND.into(),
        host_id: owner_ad.host_id.clone(),
        boot_id: owner_ad.boot_id.clone(),
        capability_id: conduit_std_offers::JSON_SNAPSHOT_PUBLISH_IMPLEMENTATION.into(),
    };
    let binding = ResourceReferenceBinding {
        identity: reference.identity,
        version: reference.lifetime.version,
        content_profile: reference.content_profile.clone(),
        access_class: reference.access_class.clone(),
        handle: "fixture/recording".into(),
        authority_contract: grant.contract_id.clone(),
        authority_grant: grant.grant_id.clone(),
        maximum_bytes: 4096,
        maximum_items: Some(1),
        availability: ResourceReferenceAvailability::Available,
    };
    let selected = SelectedJsonSnapshotResidence::prepare(
        std::fs::File::open(&root).unwrap(),
        reference.clone(),
        grant.clone(),
        binding.clone(),
    )
    .unwrap();
    let selected =
        crate::durable_host::selected_host_configuration::body_residence::authentication_fixture(
            &owner_ad,
            &source(),
            selected,
        );
    owner.attach_residence(selected.clone()).unwrap();
    let owner_peer = owner.member_carrier_peer().unwrap();
    let (challenge, owner_signature) = owner
        .begin_member_recording(&carrier.session_id, [12; 32])
        .unwrap();
    conduit_body::verify_current_member_payload_challenge(
        &challenge,
        &owner_peer,
        &owner_signature,
    )
    .unwrap();
    assert_eq!(challenge.selected_scope, pending.reference_scope());
    assert!(owner
        .begin_member_recording(&carrier.session_id, [12; 32])
        .is_err());
    let signed = key.sign(
        &conduit_body::current_member_payload_transcript(&challenge, pending.content().as_bytes())
            .unwrap(),
    );
    let attributed = owner
        .authenticate_member_recording(&carrier.session_id, pending.content().as_bytes(), &signed)
        .unwrap();
    assert_eq!(attributed.payload(), pending.content().as_bytes());
    assert!(owner
        .authenticate_member_recording(&carrier.session_id, pending.content().as_bytes(), &signed)
        .is_err());

    let (challenge, _) = owner
        .begin_member_recording(&carrier.session_id, [12; 32])
        .unwrap();
    let signed = key.sign(
        &conduit_body::current_member_payload_transcript(&challenge, pending.content().as_bytes())
            .unwrap(),
    );
    assert!(owner
        .authenticate_member_recording(&carrier.session_id, pending.content().as_bytes(), &[0; 64])
        .is_err());
    assert!(owner
        .authenticate_member_recording(&carrier.session_id, pending.content().as_bytes(), &signed)
        .is_err());
    assert!(owner
        .inspect_current_member_carrier(&carrier.session_id)
        .is_ok());
    let (changed_scope, _) = owner
        .begin_member_recording(&carrier.session_id, [12; 32])
        .unwrap();
    let old_signature = key.sign(
        &conduit_body::current_member_payload_transcript(
            &changed_scope,
            pending.content().as_bytes(),
        )
        .unwrap(),
    );
    let mut replacement_reference = reference;
    replacement_reference.lifetime.version = ResourceVersionIdentity::from_digest([23; 32]);
    let mut replacement_binding = binding;
    replacement_binding.version = replacement_reference.lifetime.version;
    let replacement = SelectedJsonSnapshotResidence::prepare(
        std::fs::File::open(&root).unwrap(),
        replacement_reference,
        grant,
        replacement_binding,
    )
    .unwrap();
    owner.residence = Some(
        crate::durable_host::selected_host_configuration::body_residence::authentication_fixture(
            &owner_ad,
            &source(),
            replacement,
        ),
    );
    assert!(owner
        .authenticate_member_recording(
            &carrier.session_id,
            pending.content().as_bytes(),
            &old_signature
        )
        .is_err());
    owner.residence = Some(selected);
    assert!(owner
        .authenticate_member_recording(
            &carrier.session_id,
            pending.content().as_bytes(),
            &old_signature
        )
        .is_err());
    let (stale, _) = owner
        .begin_member_recording(&carrier.session_id, [12; 32])
        .unwrap();
    let stale_signature = key.sign(
        &conduit_body::current_member_payload_transcript(&stale, pending.content().as_bytes())
            .unwrap(),
    );
    owner.member_leave(&root, &credential).unwrap();
    assert!(owner
        .authenticate_member_recording(
            &carrier.session_id,
            pending.content().as_bytes(),
            &stale_signature
        )
        .is_err());
    assert!(owner
        .authenticate_member_recording(
            &carrier.session_id,
            pending.content().as_bytes(),
            &stale_signature
        )
        .is_err());
    owner
        .retire_current_member_carrier(&carrier.session_id)
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}
