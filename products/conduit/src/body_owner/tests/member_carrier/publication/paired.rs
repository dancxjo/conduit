//! Two independently installed producers use retained membership on one Body.
use super::*;
use crate::durable_host::routed_join::{run_on_pinned_tls, PublicationFixture};
use conduit_body::{BodyId, FederationPeer, SpawnInvitationSecret};
use conduit_dht11_observation::recording::PendingRecordingSnapshot;

// The second producer and recovered History owner run while the first
// producer fixture is still on the stack. Bound this test explicitly so
// it also works with the default libtest stack on debug builds.
pub(super) fn run_pair() {
    std::thread::Builder::new()
        .name("paired-recording-history".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(|| run(true, Some(InstalledRoute::Pair)))
        .unwrap()
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
}

pub(super) fn publish_second(
    root: &Path,
    body: &BodyId,
    first_owner: &FederationPeer,
    first_reference: &BoundedResourceRef,
    first_context: RecordingContext<'_>,
    first_payload: &[u8],
    live_service: Option<&Path>,
) {
    let mut producer = crate::durable_host::membership::producer_fixture();
    let mut advertisement = producer.receipt.host_advertisement.clone();
    advertisement.boot_id = "fixture/second-producer-boot".into();
    assert_ne!(&advertisement.host_id, first_context.host);
    assert_ne!(&advertisement.boot_id, first_context.boot);
    let plan: PlanId = "plan/second-recording-fixture".into();
    let play =
        bind_active_play(&plan, &advertisement.host_id, &advertisement.boot_id, 0).active_play_id;
    let context = || RecordingContext {
        host: &advertisement.host_id,
        boot: &advertisement.boot_id,
        plan: &plan,
        play: &play,
    };
    let contract = ObservationContract::prepare().unwrap();
    let reference = BoundedResourceRef {
        identity: ResourceSemanticIdentity::from_digest([71; 32]),
        extent: ResourceExtent {
            bytes: PreparedRecordingSnapshot::content_bytes(context(), &contract, 2).unwrap()
                as u64,
            items: Some(1),
        },
        lifetime: ResourceLifetime {
            version: ResourceVersionIdentity::from_digest([72; 32]),
            expires_at: None,
        },
        ..first_reference.clone()
    };
    let mut snapshot =
        PreparedRecordingSnapshot::prepare(context(), &contract, 2, &reference).unwrap();
    snapshot
        .append(1, 901, RecordingDisposition::CaptureTimeout, None)
        .unwrap();
    assert_eq!(
        snapshot
            .append(3, 1100, RecordingDisposition::CaptureTimeout, None)
            .unwrap(),
        conduit_dht11_observation::recording::ChunkAppend::Buffered {
            gap_before: Some((2, 2))
        },
    );
    let pending: PendingRecordingSnapshot =
        PreparedRecordingSnapshot::take_pending(&mut Some(snapshot)).unwrap();
    RecordingResidence::open(&producer.root)
        .unwrap()
        .retain(context(), &pending)
        .unwrap();

    let selected = conduit_std_host::RecordingSelection::new(
        advertisement.host_id.clone(),
        advertisement.boot_id.clone(),
        plan.clone(),
        play.clone(),
        ObservationContract::prepare().unwrap(),
        2,
    )
    .unwrap();
    let (host_source, plot_source) = sources(root, &reference, Some(&selected));
    let host_path = root.join("second-recording.host.conduit");
    let source_path = root.join("second-recording.conduit");
    let producer_path = root.join("second-recording-producer.json");
    std::fs::write(&host_path, host_source).unwrap();
    std::fs::write(&source_path, &plot_source).unwrap();
    crate::durable_host::write_json_atomic(
        &producer_path,
        &serde_json::json!({
            "schema": "conduit.environment/recording-producer@1",
            "host_id": advertisement.host_id, "boot_id": advertisement.boot_id,
            "plan_id": plan, "active_play_id": play, "samples": 2,
        }),
    )
    .unwrap();
    recovery::configure_recorder(root, &host_path, &source_path, &producer_path);

    let retained = state::load(root).unwrap().unwrap();
    assert_eq!(&retained.body_id, body);
    let (host, residence) = recovery::initialize_retained_recorder(
        root,
        StdHostConfig {
            host_id: first_owner.host_id.clone(),
            boot_id: "boot/second-recording-owner".into(),
            offer_generation: first_owner.offer_generation,
        },
    )
    .unwrap();
    let mut owner = Owner::resume(host, retained).unwrap();
    owner.restore_execution(root).unwrap();
    owner.attach_residence(residence).unwrap();
    std::fs::write(root.join("body/source.conduit"), &plot_source).unwrap();
    owner.persist(root).unwrap();
    let owner_peer = owner
        .prepare_installed_member_carrier_receiver(root)
        .unwrap();
    assert_eq!(owner_peer.host_id, first_owner.host_id);
    assert_eq!(owner_peer.verifying_key, first_owner.verifying_key);
    assert_ne!(owner_peer.boot_id, first_owner.boot_id);
    owner
        .verify_committed_recording_for_history(
            root,
            first_reference,
            RecordingContext { ..first_context },
            first_payload,
        )
        .unwrap();

    let invitation = owner.issue_invitation(root, 60, None).unwrap();
    let invitation_key = SpawnInvitationSecret::from_csprng_bytes(invitation.secret).unwrap();
    let request = conduit_body::PortableSpawnAdmissionRequest {
        schema: conduit_body::SPAWN_ADMISSION_REQUEST_SCHEMA.into(),
        invitation_id: invitation.claim.invitation_id.clone(),
        body_id: invitation.claim.body_id.clone(),
        host_advertisement: advertisement.clone(),
        nonce: invitation.claim.nonce,
        signature: invitation_key
            .sign(&invitation.claim.signing_transcript(
                &advertisement.host_id,
                &advertisement.boot_id,
                advertisement.offer_generation,
            ))
            .to_vec(),
        membership_admitted: false,
        plan_created: false,
        play_created: false,
    };
    let receipt = owner
        .admit_invited(root, request.clone(), advertisement.host_id.as_str())
        .unwrap();
    let credential = receipt.credential.clone();
    assert_eq!(&credential.body_id, body);
    producer.replace_admission(invitation, request, receipt);
    crate::durable_host::membership::complete_fixture_join(&producer).unwrap();
    crate::durable_host::write_json_atomic(&producer.root.join("body/member-contact.json"), &serde_json::json!({
        "schema": "conduit.body/member-contact@1",
        "body_id": credential.body_id, "part_id": credential.part_id, "host_id": credential.host_id,
        "owner": owner_peer, "reachability": "wss://192.0.2.1:443",
        "authentication": { "server_identity": "192.0.2.1", "transport_binding_sha256": vec![1u8; 32] },
        "reconnect_after_millis": 1000, "attempt_timeout_millis": 1000, "maximum_attempts": 1,
    })).unwrap();

    let owner = run_on_pinned_tls(
        owner,
        root,
        &producer.root,
        &credential,
        &advertisement,
        Some(PublicationFixture::new(context(), &pending).interrupt_receipt()),
        false,
    );
    assert_eq!(&owner.session.evidence().body_id, body);
    owner
        .verify_committed_recording_for_history(
            root,
            &reference,
            context(),
            pending.content().as_bytes(),
        )
        .unwrap();
    owner
        .verify_committed_recording_for_history(
            root,
            first_reference,
            RecordingContext { ..first_context },
            first_payload,
        )
        .unwrap();
    let residence = RecordingResidence::open(&producer.root).unwrap();
    assert_eq!(
        residence.reopen_signed_generation().unwrap().0.content(),
        pending.content()
    );
    drop(residence);
    let owner = run_on_pinned_tls(
        owner,
        root,
        &producer.root,
        &credential,
        &advertisement,
        Some(PublicationFixture::new(context(), &pending)),
        false,
    );
    assert_eq!(&owner.session.evidence().body_id, body);
    recovery::verify_after_process_restart(&producer.root, &reference, None);
    drop(owner);
    history::prove_paired_retained_face(
        root,
        body,
        [
            (first_reference, first_context, first_payload),
            (&reference, context(), pending.content().as_bytes()),
        ],
        StdHostConfig {
            host_id: first_owner.host_id.clone(),
            boot_id: "boot/paired-history-owner".into(),
            offer_generation: first_owner.offer_generation,
        },
        live_service,
    );
}
