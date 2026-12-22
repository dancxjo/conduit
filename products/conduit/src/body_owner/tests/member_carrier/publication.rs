//! Current-member attribution into an independently selected real file Host Call.
//! Producer Plan and Play are software fixtures. The test reopens producer custody on disk.
use super::*;
use crate::durable_host::membership::{RecordingRecovery, RecordingResidence};
use conduit_core::*;
use conduit_dht11_observation::{
    recording::{
        PreparedRecordingReader, PreparedRecordingSnapshot, RecordingContext, RecordingDisposition,
    },
    ObservationContract,
};
use conduit_std_host::StdHostConfig;
use std::{path::Path, sync::Mutex};

// Each case qualifies a single Owner and producer under their real protocol
// deadlines. Schedule these multi-process fixtures separately in the parallel
// product shard; libtest concurrence is outside the fixture topology.
static RECORDING_FIXTURE: Mutex<()> = Mutex::new(());

#[path = "publication/history.rs"]
mod history;

#[path = "publication/paired.rs"]
mod paired;

fn sources(
    root: &Path,
    reference: &BoundedResourceRef,
    producer: Option<&conduit_std_host::RecordingSelection>,
) -> (String, String) {
    let hex: String = reference
        .encode()
        .unwrap()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let (payload_type, kind) = if producer.is_some() {
        (
            "RecordingChunk <= 4096B",
            "environment/publish-recording-chunk",
        )
    } else {
        ("JsonText", "resource/publish-json-snapshot")
    };
    let source = format!("plot present-reference (\n >> reference: ResourceRef\n selected: ResourceRef? >>\n) {{\n reference >> (some(.)) >> selected\n}}\nplot neutral-residence (\n >> payload: {payload_type}\n current: $ResourceRef? >>\n) {{\n publication: {kind}(\"{hex}\")\n present: present-reference\n seed: keep ResourceRef? <= 1KiB for life\n payload >> publication.source\n publication.value >> present.reference\n present.selected >> seed\n seed >> current\n}}\n");
    let content = ResourceContentRequirement {
        identity: reference.identity,
        version: reference.lifetime.version,
        content_profile: reference.content_profile.clone(),
        maximum_bytes: 4096,
        maximum_items: 1,
        retention: ResourceRetention::ExternalDurable,
        sharing: ResourceSharing::SingleWriterPublished,
        access: ResourceAccessMode::WriteCandidatePublish,
        generation_slots: 1,
        reader_leases: 1,
        publication_slots: 1,
        sensitive: true,
    };
    let offer = if let Some(producer) = producer {
        producer.offer_for(content, reference).unwrap()
    } else {
        conduit_std_offers::json_snapshot_offer(content).unwrap()
    };
    let json_bytes = u64::from(
        offer
            .resource_requirements
            .iter()
            .find(|requirement| requirement.class_id.as_str() == RUNTIME_MEMORY_RESOURCE_CLASS)
            .unwrap()
            .units,
    );
    let state_bytes = 64 * 1024 * 1024 - json_bytes;
    let host = format!(
        r#"host neutral-residence {{
 schema = 1
 target = {{architecture: "x86_64", machine: "computer", os: "linux"}}
 base = {{kind: "timer/monotonic", implementation: "hosted/monotonic-clock@1"}}
 base = {{kind: "{}", implementation: "{}", initialization: {{preparation-pool: "local/state-preparation", directory: {}}}}}
 base = {{kind: "{}", implementation: "{}", initialization: {{preparation-pool: "local/json-preparation", directory: {}, reference: "{hex}", operation: "publish", admission: "operator-admitted"}}}}
 need = {{id: "local/json", class: "{}", slots: 1, bytes: 4096}}
 need = {{id: "local/json-preparation", class: "conduit.resource/runtime-memory@1", slots: {json_bytes}, bytes: {json_bytes}}}
 need = {{id: "local/state", class: "{}", slots: 1, bytes: 1024}}
 need = {{id: "local/state-preparation", class: "conduit.resource/runtime-memory@1", slots: {state_bytes}, bytes: {state_bytes}}}
 need = {{id: "local/timer", class: "conduit.resource/timer-slot@1", slots: 8, bytes: 512}}
 limits = {{static_memory_bytes: 16777216, heap_arena_bytes: 134217728, queue_items: 4096, buffered_bytes: 16777216, active_instances: 512, operation_slots: 256, timer_slots: 128, line_sessions: 64, evidence_items: 4096}}
}}"#,
        conduit_std_offers::BODY_STATE_DIRECTORY_BASE,
        conduit_std_offers::BODY_STATE_DIRECTORY_DRIVER,
        serde_json::to_string(&root.join("body-state")).unwrap(),
        conduit_std_offers::JSON_SNAPSHOT_BASE,
        conduit_std_offers::JSON_SNAPSHOT_DIRECTORY_DRIVER,
        serde_json::to_string(&root.join("snapshots")).unwrap(),
        conduit_std_offers::JSON_SNAPSHOT_ACCESS_CLASS,
        conduit_std_offers::STATE_VALUE_DURABLE_RESOURCE_CLASS
    );
    (host, source)
}

#[test]
fn authenticated_chunk_reaches_independently_selected_residence_publication() {
    run(false, None);
}

#[test]
fn authenticated_chunk_commits_in_the_same_owner_recording_image() {
    run(true, None);
}

#[test]
fn selected_owner_route_returns_acceptance_only_for_the_retained_source_commit() {
    run(true, Some(InstalledRoute::Retained));
}

#[test]
fn installed_producer_publishes_and_retires_on_pinned_tls() {
    run(true, Some(InstalledRoute::Publish));
}

#[test]
fn same_body_accepts_and_retires_two_independent_installed_recording_producers() {
    run(true, Some(InstalledRoute::Pair));
}

#[path = "publication/recovery.rs"]
mod recovery;

#[test]
fn fresh_boot_after_recorder_effect_recovers_and_retires_exact_generation() {
    run(true, Some(InstalledRoute::Interrupted));
}

#[test]
fn fresh_boot_recovers_signed_recording_that_never_reached_owner() {
    run(true, Some(InstalledRoute::BeforePayload));
}

#[test]
fn fresh_boot_recovers_and_retires_from_archived_recorder_acceptance() {
    run(true, Some(InstalledRoute::Archived));
}

enum InstalledRoute {
    Retained,
    Archived,
    Interrupted,
    Publish,
    BeforePayload,
    Pair,
}

fn run(recording: bool, installed_route: Option<InstalledRoute>) {
    let _fixture = RECORDING_FIXTURE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let live_service = match installed_route {
        Some(InstalledRoute::Publish | InstalledRoute::Pair) => {
            std::env::var_os("CONDUIT_COMMITTED_RECORDING_SERVICE_DIR")
                .map(std::path::PathBuf::from)
        }
        _ => None,
    };
    let root = if let Some(service) = live_service.as_ref() {
        assert!(service.is_absolute());
        std::fs::create_dir(service).expect("browser service directory must be fresh");
        service.join("state")
    } else {
        std::env::temp_dir().join(crate::durable_host::fresh_identity(
            "recording-residence",
            "test",
        ))
    };
    std::fs::create_dir_all(root.join("snapshots")).unwrap();
    std::fs::create_dir(root.join("body-state")).unwrap();
    crate::durable_host::write_json_atomic(
        &root.join("installation.json"),
        &crate::durable_host::Installation {
            schema: crate::durable_host::INSTALL_SCHEMA.into(),
            host_id: "host/owner-test".into(),
            release_source_identity: "source/test".into(),
            release_bundle_sha256: crate::durable_host::digest(b"test"),
            product_executable: "fixture-unused".into(),
            body_state: None,
            joined_body_state: None,
            selected_speech: None,
            selected_model: None,
            selected_host_configuration: None,
            selected_todo_checkpoint: None,
        },
    )
    .unwrap();
    let mut producer = crate::durable_host::membership::producer_fixture();
    let advertisement = producer.receipt.host_advertisement.clone();
    let producer_host = advertisement.host_id.clone();
    let producer_boot = advertisement.boot_id.clone();
    let sampler = installed_route.as_ref().and_then(|route| {
        recovery::sampler_generation(
            &root,
            &producer_host,
            &producer_boot,
            matches!(route, InstalledRoute::Publish | InstalledRoute::Pair),
        )
    });
    let plan = sampler
        .as_ref()
        .map_or_else(|| "plan/fixture-producer".into(), |s| s.plan_id.clone());
    let play = sampler.as_ref().map_or_else(
        || "play/fixture-producer".into(),
        |s| s.active_play_id.clone(),
    );
    let context = || RecordingContext {
        host: &producer_host,
        boot: &producer_boot,
        plan: &plan,
        play: &play,
    };
    let contract = ObservationContract::prepare().unwrap();
    let extent = PreparedRecordingSnapshot::content_bytes(context(), &contract, 1).unwrap();
    let reference = BoundedResourceRef {
        identity: ResourceSemanticIdentity::from_digest(
            [if sampler.is_some() { 3 } else { 61 }; 32],
        ),
        content_profile: "text/json-utf8@1".into(),
        access_class: "resource/snapshot@1".into(),
        extent: ResourceExtent {
            bytes: extent as u64,
            items: Some(1),
        },
        lifetime: ResourceLifetime {
            version: ResourceVersionIdentity::from_digest(
                [if sampler.is_some() { 4 } else { 62 }; 32],
            ),
            expires_at: None,
        },
    };
    let pending = if let Some(sampler) = sampler {
        if !matches!(
            installed_route,
            Some(InstalledRoute::Publish | InstalledRoute::Pair)
        ) {
            let mut reader = PreparedRecordingReader::prepare(context(), &contract).unwrap();
            reader.read(&sampler.sealed).unwrap();
            let sample = reader.sample(0).unwrap();
            assert_eq!(sample.disposition, RecordingDisposition::CaptureTimeout);
            assert_eq!(sample.sampled_at_boot_ms, recovery::CAPTURED_AT_BOOT_MS);
            assert!(sample.observation.is_none());
        }
        conduit_dht11_observation::recording::PendingRecordingSnapshot::recover(
            context(),
            &contract,
            1,
            &reference,
            &sampler.reference,
            &sampler.sealed,
        )
        .unwrap()
    } else {
        let mut snapshot =
            PreparedRecordingSnapshot::prepare(context(), &contract, 1, &reference).unwrap();
        if matches!(
            installed_route,
            Some(InstalledRoute::Publish | InstalledRoute::Pair)
        ) {
            recovery::append_decoded_capture(&mut snapshot, &contract);
        } else {
            snapshot
                .append(1, 10, RecordingDisposition::CaptureTimeout, None)
                .unwrap();
        }
        PreparedRecordingSnapshot::take_pending(&mut Some(snapshot)).unwrap()
    };
    let residence = RecordingResidence::open(&producer.root).unwrap();
    assert!(matches!(
        residence
            .recover(context(), &contract, 1, &reference)
            .unwrap(),
        RecordingRecovery::Absent
    ));
    residence.retain(context(), &pending).unwrap();
    assert!(RecordingResidence::open(&producer.root).is_err());
    drop(residence);
    let residence = RecordingResidence::open(&producer.root).unwrap();
    let unsigned = residence
        .reopen_unsigned_generation(&advertisement)
        .unwrap();
    assert_eq!(unsigned.content(), pending.content());
    let mut different_boot = advertisement.clone();
    different_boot.boot_id = "boot/wrong-unsigned-producer".into();
    assert!(residence
        .reopen_unsigned_generation(&different_boot)
        .is_err());
    if matches!(
        installed_route,
        Some(InstalledRoute::Publish | InstalledRoute::Pair)
    ) {
        let file = producer.root.join("body/recording-generation.json");
        let mut legacy: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        legacy.as_object_mut().unwrap().remove("selection").unwrap();
        crate::durable_host::write_json_atomic(&file, &legacy).unwrap();
        assert!(residence
            .reopen_unsigned_generation(&advertisement)
            .is_err());
        residence.retain(context(), &pending).unwrap();
        let reopened = residence
            .reopen_unsigned_generation(&advertisement)
            .unwrap();
        assert_eq!(reopened.content(), pending.content());
    }
    let RecordingRecovery::Pending(pending) = residence
        .recover(context(), &contract, 1, &reference)
        .unwrap()
    else {
        panic!("producer generation disappeared before acceptance");
    };
    let selected_producer = std::sync::Arc::new(
        conduit_std_host::RecordingSelection::new(
            producer_host.clone(),
            producer_boot.clone(),
            plan.clone(),
            play.clone(),
            ObservationContract::prepare().unwrap(),
            1,
        )
        .unwrap(),
    );
    let (host_source, source_text) = sources(
        &root,
        &reference,
        recording.then_some(selected_producer.as_ref()),
    );
    let config = StdHostConfig {
        host_id: "host/owner-test".into(),
        boot_id: "boot/recording-owner".into(),
        offer_generation: OfferGeneration(1),
    };
    if recording {
        assert!(crate::durable_host::selected_host_configuration::body_residence::initialized_test_fixture(
            config.clone(), &host_source, &source_text,
        ).is_err(), "recording Source must not acquire ambient producer selection");
    }
    let (host, selection, source) = if recording {
        let host_path = root.join("recording.host.conduit");
        let source_path = root.join("recording.conduit");
        let producer_path = root.join("recording-producer.json");
        std::fs::write(&host_path, &host_source).unwrap();
        std::fs::write(&source_path, &source_text).unwrap();
        crate::durable_host::write_json_atomic(
            &producer_path,
            &serde_json::json!({
                "schema": "conduit.environment/recording-producer@1",
                "host_id": producer_host,
                "boot_id": producer_boot,
                "plan_id": plan,
                "active_play_id": play,
                "samples": 1,
            }),
        )
        .unwrap();
        recovery::configure_recorder(&root, &host_path, &source_path, &producer_path);
        std::fs::remove_file(producer_path).unwrap();
        recovery::initialize_retained_recorder(&root, config).map(|(host, selection)| {
            let source = crate::plot_source::parse(&source_text)
                .unwrap()
                .expand_entry_for_authoring()
                .unwrap();
            (host, selection, source)
        })
    } else {
        crate::durable_host::selected_host_configuration::body_residence::initialized_test_fixture(
            config,
            &host_source,
            &source_text,
        )
    }
    .unwrap();
    let mut owner = Owner::open(host, resident(&source), None, "Recording fixture").unwrap();
    owner.attach_residence(selection).unwrap();
    owner.persist(&root).unwrap();
    if installed_route.is_some() {
        owner
            .prepare_installed_member_carrier_receiver(&root)
            .unwrap();
    } else {
        owner.prepare_current_member_carrier_receiver().unwrap();
    }
    let invitation = owner.issue_invitation(&root, 60, None).unwrap();
    let key = conduit_body::SpawnInvitationSecret::from_csprng_bytes(invitation.secret).unwrap();
    let request = conduit_body::PortableSpawnAdmissionRequest {
        schema: conduit_body::SPAWN_ADMISSION_REQUEST_SCHEMA.into(),
        invitation_id: invitation.claim.invitation_id.clone(),
        body_id: invitation.claim.body_id.clone(),
        host_advertisement: advertisement.clone(),
        nonce: invitation.claim.nonce,
        signature: key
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
        .admit_invited(&root, request.clone(), advertisement.host_id.as_str())
        .unwrap();
    let credential = receipt.credential.clone();
    producer.replace_admission(invitation, request, receipt);
    crate::durable_host::membership::complete_fixture_join(&producer).unwrap();
    let owner_peer = owner.member_carrier_peer().unwrap();
    let pin = serde_json::json!({
        "schema":"conduit.body/member-contact@1", "body_id":credential.body_id,
        "part_id":credential.part_id, "host_id":credential.host_id, "owner":owner_peer,
        "reachability":"wss://192.0.2.1:443", "authentication":{
            "server_identity":"192.0.2.1", "transport_binding_sha256":vec![1u8; 32]
        }, "reconnect_after_millis":1000, "attempt_timeout_millis":1000, "maximum_attempts":1
    });
    crate::durable_host::write_json_atomic(&producer.root.join("body/member-contact.json"), &pin)
        .unwrap();
    if matches!(
        installed_route,
        Some(InstalledRoute::Publish | InstalledRoute::Pair)
    ) {
        use crate::durable_host::routed_join::{run_on_pinned_tls, PublicationFixture};
        recovery::verify_decoded_capture(context(), &contract, pending.content());
        std::fs::write(root.join("body/source.conduit"), &source_text).unwrap();
        drop(residence);
        run_on_pinned_tls(
            owner,
            &root,
            &producer.root,
            &credential,
            &advertisement,
            Some(PublicationFixture::new(context(), &pending)),
            false,
        );
        let history = state::execution_history(&root).unwrap();
        let receipts = history["receipts"].as_array().unwrap();
        assert_eq!(receipts.len(), 1);
        assert_eq!(
            receipts[0]["recording_acceptance"]["accepting_play"],
            receipts[0]["play"]["active_play_id"]
        );
        recovery::verify_after_process_restart(&producer.root, &reference, None);
        if matches!(installed_route, Some(InstalledRoute::Pair)) {
            paired::publish_second(
                &root,
                &credential.body_id,
                &owner_peer,
                &reference,
                context(),
                pending.content().as_bytes(),
                live_service.as_deref(),
            );
            if live_service.is_none() {
                std::fs::remove_dir_all(root).unwrap();
            }
            return;
        }
        history::prove_retained_face(
            &root,
            &credential.body_id,
            &reference,
            context(),
            pending.content().as_bytes(),
            StdHostConfig {
                host_id: owner_peer.host_id.clone(),
                boot_id: "boot/recording-history-reopened".into(),
                offer_generation: owner_peer.offer_generation,
            },
            live_service.as_deref(),
        );
        if live_service.is_none() {
            std::fs::remove_dir_all(root).unwrap();
        }
        return;
    }
    let (carrier, _) = begin(&mut owner, &credential, &advertisement);
    owner
        .complete_current_member_carrier(&carrier, signature(&carrier, &key))
        .unwrap();
    let request = crate::durable_host::membership::PendingProducerChallenge::begin().unwrap();
    let (challenge, owner_signature) = owner
        .begin_member_recording(&carrier.session_id, request.nonce())
        .unwrap();
    conduit_body::verify_current_member_payload_challenge(
        &challenge,
        &owner.member_carrier_peer().unwrap(),
        &owner_signature,
    )
    .unwrap();
    let signed = crate::durable_host::membership::sign_pending_recording(
        &producer.root,
        &credential,
        &advertisement,
        context(),
        &pending,
        &challenge,
        &owner_signature,
        request,
    )
    .unwrap();
    let prior_attempt = signed;
    let mut changed = pending.content().as_bytes().to_vec();
    let last_record_byte = changed.len() - 3;
    changed[last_record_byte] = if changed[last_record_byte] == b'0' {
        b'1'
    } else {
        b'0'
    };
    assert!(owner
        .authenticate_member_recording(&carrier.session_id, &changed, prior_attempt.signature())
        .is_err());
    assert!(std::fs::read_dir(root.join("snapshots"))
        .unwrap()
        .next()
        .is_none());
    assert!(owner.session.realization().is_none());
    assert_eq!(pending.content().len(), changed.len());
    let request = crate::durable_host::membership::PendingProducerChallenge::begin().unwrap();
    let (challenge, owner_signature) = if installed_route.is_some() {
        owner.begin_installed_member_recording(&root, &carrier.session_id, request.nonce())
    } else {
        owner.begin_member_recording(&carrier.session_id, request.nonce())
    }
    .unwrap();
    let signed = crate::durable_host::membership::sign_pending_recording(
        &producer.root,
        &credential,
        &advertisement,
        context(),
        &pending,
        &challenge,
        &owner_signature,
        request,
    )
    .unwrap();
    if let Some(route) = installed_route {
        let before_payload = matches!(route, InstalledRoute::BeforePayload);
        let archived = matches!(route, InstalledRoute::Archived);
        residence.retain_attempt(&signed).unwrap();
        residence.retain_attempt(&signed).unwrap();
        assert!(residence
            .reopen_unsigned_generation(&advertisement)
            .is_err());
        assert!(residence.retain_attempt(&prior_attempt).is_err());
        std::fs::write(root.join("body/source.conduit"), &source_text).unwrap();
        let committed = match route {
            InstalledRoute::Retained | InstalledRoute::Archived => Some(
                owner
                    .publish_member_recording(
                        &root,
                        &carrier.session_id,
                        pending.content().as_bytes(),
                        signed.signature(),
                        5000,
                    )
                    .unwrap(),
            ),
            InstalledRoute::Interrupted => {
                recovery::interrupt_after_recorder_effect(
                    &mut owner,
                    &root,
                    &reference,
                    &carrier.session_id,
                    pending.content().as_bytes(),
                    signed.signature(),
                );
                None
            }
            InstalledRoute::BeforePayload => {
                assert!(root.join("body/recording-challenge.json").is_file());
                assert!(!root.join("body/recording-attempt.json").exists());
                assert!(std::fs::read_dir(root.join("snapshots"))
                    .unwrap()
                    .next()
                    .is_none());
                None
            }
            InstalledRoute::Publish | InstalledRoute::Pair => {
                unreachable!("installed publication was already exercised")
            }
        };
        assert!(!root.join("body/recording-acceptance.json").exists());
        if let Some((committed_play, acceptance)) = &committed {
            assert!(!root.join("body/recording-attempt.json").exists());
            let history = super::super::super::state::execution_history(&root).unwrap();
            let retained =
                &history["receipts"].as_array().unwrap().last().unwrap()["recording_acceptance"];
            assert_eq!(
                retained["accepting_play"],
                serde_json::json!(committed_play)
            );
            assert_eq!(
                retained["producer_signature"],
                serde_json::json!(signed.signature().as_slice())
            );
            assert_eq!(
                retained["acceptance_signature"],
                serde_json::json!(acceptance.to_vec())
            );
            let replay = owner
                .recover_member_recording_acceptance(
                    &root,
                    &carrier.session_id,
                    pending.content().as_bytes(),
                    signed.signature(),
                )
                .unwrap();
            assert_eq!(replay, (committed_play.clone(), *acceptance));
            assert!(owner
                .recover_member_recording_acceptance(
                    &root,
                    &carrier.session_id,
                    &changed,
                    signed.signature(),
                )
                .is_err());
            owner
                .retire_current_member_carrier(&carrier.session_id)
                .unwrap();
            owner.member_leave(&root, &credential).unwrap();
        }
        drop(residence);
        let residence = RecordingResidence::open(&producer.root).unwrap();
        let (reopened, retained_attempt) = residence.reopen_signed_generation().unwrap();
        assert_eq!(reopened.expected_reference(), pending.expected_reference());
        assert_eq!(reopened.content(), pending.content());
        assert_eq!(retained_attempt.signature(), signed.signature());
        let mut foreign_boot = advertisement.clone();
        foreign_boot.boot_id = "boot/unadmitted-recording-recovery".into();
        if let Some((committed_play, acceptance)) = &committed {
            assert!(retained_attempt
                .verify_recovered_acceptance(
                    &producer.root,
                    &credential,
                    &foreign_boot,
                    &pending,
                    committed_play,
                    acceptance,
                )
                .is_err());
        }
        if archived {
            // Supply a later custody record so the ordinary offline transfer
            // can retire the original, genuinely signed Recorder receipt.
            owner
                .retain_execution(
                    &root,
                    owner.session.clone(),
                    serde_json::json!({
                        "body_id": owner.session.evidence().body_id,
                        "fixture": "later-execution-custody",
                    }),
                )
                .unwrap();
        }
        drop(owner);
        if archived {
            let preview = state::retire_execution_prefix(&root, 1, None).unwrap();
            let index = preview["index_sha256"].as_str().unwrap();
            state::retire_execution_prefix(&root, 1, Some(index)).unwrap();
            let history = state::execution_history(&root).unwrap();
            let [live] = history["receipts"].as_array().unwrap().as_slice() else {
                panic!("only the later custody record should remain live");
            };
            assert_eq!(live["fixture"], "later-execution-custody");
            assert!(live.get("recording_acceptance").is_none());
            assert_eq!(history["retired_archives"].as_array().unwrap().len(), 1);
        }
        let retained = state::load(&root).unwrap().unwrap();
        let (fresh_host, selection) = recovery::initialize_retained_recorder(
            &root,
            StdHostConfig {
                host_id: owner_peer.host_id.clone(),
                boot_id: "boot/recording-owner-reopened".into(),
                offer_generation: owner_peer.offer_generation,
            },
        )
        .unwrap();
        let mut owner = Owner::resume(fresh_host, retained).unwrap();
        owner.restore_execution(&root).unwrap();
        owner.attach_residence(selection).unwrap();
        owner.persist(&root).unwrap();
        let fresh_peer = owner
            .prepare_installed_member_carrier_receiver(&root)
            .unwrap();
        assert_eq!(fresh_peer.host_id, owner_peer.host_id);
        assert_eq!(fresh_peer.verifying_key, owner_peer.verifying_key);
        assert_ne!(fresh_peer.boot_id, owner_peer.boot_id);

        let mut refreshed_pin = pin;
        refreshed_pin["owner"] = serde_json::json!(fresh_peer);
        let contact_path = root.join("fixture-current-owner-contact.json");
        crate::durable_host::write_json_atomic(&contact_path, &refreshed_pin).unwrap();
        crate::durable_host::membership::install_member_contact(
            &producer.root,
            &contact_path,
            true,
        )
        .unwrap();

        let mut returned_advertisement = advertisement.clone();
        returned_advertisement.boot_id = "boot/admitted-recording-recovery".into();
        returned_advertisement.offer_generation.0 += 1;
        let return_challenge = owner
            .begin_member_return(&credential, &returned_advertisement)
            .unwrap();
        let proof = crate::durable_host::membership::sign_return_challenge(
            &producer.root,
            &credential,
            &returned_advertisement,
            &return_challenge,
            crate::durable_host::current_time_millis().unwrap(),
        )
        .unwrap();
        let returned = owner.complete_member_return(&root, &proof).unwrap();
        crate::durable_host::membership::retain_returned_membership(
            &producer.root,
            &credential,
            &returned,
            &returned_advertisement,
        )
        .unwrap();
        let (new_carrier, owner_proof) = begin(&mut owner, &returned, &returned_advertisement);
        assert_eq!(new_carrier.responder, fresh_peer);
        let producer_proof = signature(&new_carrier, &key);
        conduit_body::FederatedReceivingSession::establish(
            new_carrier.clone(),
            producer_proof,
            owner_proof,
            crate::durable_host::current_time_millis().unwrap(),
        )
        .unwrap();
        owner
            .complete_current_member_carrier(&new_carrier, producer_proof)
            .unwrap();
        if committed.is_none() {
            assert!(owner
                .recover_member_recording_acceptance(
                    &root,
                    &new_carrier.session_id,
                    &changed,
                    retained_attempt.signature(),
                )
                .unwrap_err()
                .starts_with("verify retained recording payload"));
            assert_eq!(
                owner
                    .recover_member_recording_acceptance(
                        &root,
                        &new_carrier.session_id,
                        pending.content().as_bytes(),
                        prior_attempt.signature(),
                    )
                    .unwrap_err(),
                if before_payload {
                    "verify retained recording payload: MutualAuthenticationFailed"
                } else {
                    "recording recovery differs from the retained attempt"
                }
            );
            let restored = owner.session.evidence();
            assert_eq!(restored.body.state, conduit_body::BodyState::Lulled);
            if before_payload {
                assert!(restored.wakes.is_empty());
            } else {
                assert_eq!(
                    restored.wakes.last().unwrap().lifecycle,
                    conduit_body::WakeLifecycle::Failed
                );
            }
            let history = state::execution_history(&root).unwrap();
            assert!(history["receipts"].as_array().unwrap().is_empty());
            assert!(matches!(
                residence
                    .recover(context(), &contract, 1, &reference)
                    .unwrap(),
                RecordingRecovery::Pending(_)
            ));
        }
        owner
            .retire_current_member_carrier(&new_carrier.session_id)
            .unwrap();
        drop(residence);
        let history_before = state::execution_history(&root).unwrap();
        if committed.is_some() {
            owner = crate::durable_host::routed_join::verify_retirement_refusal_on_pinned_tls(
                owner,
                &root,
                &producer.root,
                &returned,
                &returned_advertisement,
            );
            assert_eq!(state::execution_history(&root).unwrap(), history_before);
        }
        crate::durable_host::routed_join::recover_on_pinned_tls(
            owner,
            &root,
            &producer.root,
            &returned,
            &returned_advertisement,
        );
        let history = state::execution_history(&root).unwrap();
        let receipts = history["receipts"].as_array().unwrap();
        assert_eq!(receipts.len(), 1);
        let archived_receipt = archived.then(|| {
            let producer_signature = serde_json::json!(signed.signature().as_slice());
            state::find_execution_receipt(&root, |receipt| {
                receipt["recording_acceptance"]["producer_signature"] == producer_signature
            })
            .unwrap()
            .unwrap()
        });
        let receipt = archived_receipt.as_ref().unwrap_or(&receipts[0]);
        let acceptance = &receipt["recording_acceptance"];
        if let Some((committed_play, signature)) = committed {
            assert_eq!(history, history_before);
            assert_eq!(
                acceptance["accepting_play"],
                serde_json::json!(committed_play)
            );
            assert_eq!(
                acceptance["acceptance_signature"],
                serde_json::json!(signature.as_slice())
            );
        } else {
            assert_eq!(
                receipts[0]["boot_id"],
                serde_json::json!(fresh_peer.boot_id)
            );
            assert_eq!(
                acceptance["accepting_play"],
                receipts[0]["play"]["active_play_id"]
            );
            assert!(!root.join("body/recording-attempt.json").exists());
            assert!(!root.join("body/recording-challenge.json").exists());
        }
        let residence = RecordingResidence::open(&producer.root).unwrap();
        assert!(matches!(
            residence
                .recover(context(), &contract, 1, &reference)
                .unwrap(),
            RecordingRecovery::Retired
        ));
        drop(residence);
        recovery::verify_after_process_restart(
            &producer.root,
            &reference,
            Some(&advertisement.boot_id),
        );
        std::fs::remove_dir_all(root).unwrap();
        return;
    }
    if !recording {
        let refused = owner
            .publish_member_recording(
                &root,
                &carrier.session_id,
                pending.content().as_bytes(),
                signed.signature(),
                5000,
            )
            .unwrap_err();
        assert_eq!(
            refused,
            "member recording publication requires a selected Recorder"
        );
        assert!(std::fs::read_dir(root.join("snapshots"))
            .unwrap()
            .next()
            .is_none());
        assert!(!root.join("body/recording-attempt.json").exists());
        assert!(state::execution_history(&root).unwrap()["receipts"]
            .as_array()
            .unwrap()
            .is_empty());
    }
    let attributed = owner
        .authenticate_member_recording(
            &carrier.session_id,
            pending.content().as_bytes(),
            signed.signature(),
        )
        .unwrap();
    // Independently selected expected provenance and semantic type, never decoded from incoming claims.
    let mut reader = PreparedRecordingReader::prepare(context(), &contract).unwrap();
    reader
        .read(core::str::from_utf8(attributed.payload()).unwrap())
        .unwrap();
    assert_eq!(reader.len(), 1);
    let bytes = attributed.payload().to_vec();
    owner.plan_selected_residence(&source).unwrap();
    let result = owner
        .run_selected_residence(&root, Some(attributed.payload().to_vec()), 5000, None)
        .unwrap();
    match result.completion {
        crate::durable_host::owner::controller::ResidenceCompletion::Published(committed) => {
            assert_eq!(committed, reference)
        }
        _ => panic!("selected publication did not commit"),
    }
    assert_eq!(
        attributed.challenge().body_id,
        result.report.report().play.body_id
    );
    assert_eq!(attributed.challenge().member.host_id, producer_host);
    assert_eq!(attributed.challenge().member.boot_id, producer_boot);
    assert_eq!(
        attributed.challenge().selected_scope,
        conduit_dht11_observation::recording::recording_reference_scope(&reference).unwrap()
    );
    if recording {
        // This admission ran the actual Recorder and published the exact
        // snapshot, but used the ordinary residence route without an acceptance
        // transaction. Recovery must require more than the file and a terminal
        // execution receipt, even for the member who signed these bytes.
        let history = super::super::super::state::execution_history(&root).unwrap();
        let receipt = history["receipts"].as_array().unwrap().last().unwrap();
        assert_eq!(
            receipt["play"],
            serde_json::json!(result.report.report().play)
        );
        assert!(receipt.get("recording_acceptance").is_none());
        assert!(owner
            .recover_member_recording_acceptance(
                &root,
                &carrier.session_id,
                &bytes,
                signed.signature(),
            )
            .is_err());
        assert!(matches!(
            residence
                .recover(context(), &contract, 1, &reference)
                .unwrap(),
            RecordingRecovery::Pending(_)
        ));
    }
    let identity = owner
        .member_carrier_identity
        .as_ref()
        .expect("actual Owner identity");
    let encoded = reference.encode().unwrap();
    let commit = identity.recording_commit_matches(&result.report, &encoded, &bytes);
    let witness = owner
        .admissions
        .as_ref()
        .unwrap()
        .current_member_continuity(
            &owner.session.evidence().membership,
            &attributed.challenge().part_id,
            &advertisement,
        )
        .unwrap();
    let acceptance =
        identity.sign_recording_acceptance(&witness, &result.report, &reference, &attributed);
    if recording {
        let acceptance = acceptance.expect("selected recording committed before acknowledgment");
        let committed_play = &result.report.report().play.active_play_id;
        assert!(prior_attempt
            .verify_acceptance(&advertisement, committed_play, &acceptance)
            .is_err());
        let verified = signed
            .verify_acceptance(&advertisement, committed_play, &acceptance)
            .unwrap();
        assert!(std::ptr::eq(verified.generation(), &pending));
        residence.retire(&verified).unwrap();
        residence.retire(&verified).unwrap();
        drop(residence);
        let recovered = RecordingResidence::open(&producer.root).unwrap();
        assert!(matches!(
            recovered
                .recover(context(), &contract, 1, &reference)
                .unwrap(),
            RecordingRecovery::Retired
        ));
        let mut another_reference = reference.clone();
        another_reference.lifetime.version = ResourceVersionIdentity::from_digest([63; 32]);
        assert!(recovered
            .recover(context(), &contract, 1, &another_reference)
            .is_err());
        assert!(recovered.retain(context(), &pending).is_err());
        assert!(recovered.advance(context(), &reference, &pending).is_err());
        let mut next =
            PreparedRecordingSnapshot::prepare(context(), &contract, 1, &another_reference)
                .unwrap();
        next.append(2, 20, RecordingDisposition::CaptureTimeout, None)
            .unwrap();
        let next = PreparedRecordingSnapshot::take_pending(&mut Some(next)).unwrap();
        let mut wrong_previous = reference.clone();
        wrong_previous.lifetime.version = ResourceVersionIdentity::from_digest([64; 32]);
        assert!(recovered
            .advance(context(), &wrong_previous, &next)
            .is_err());
        recovered.advance(context(), &reference, &next).unwrap();
        recovered.advance(context(), &reference, &next).unwrap();
        let RecordingRecovery::Pending(next_recovered) = recovered
            .recover(context(), &contract, 1, &another_reference)
            .unwrap()
        else {
            panic!("next generation was not retained");
        };
        assert_eq!(next_recovered.content(), next.content());
        assert!(matches!(
            recovered
                .recover(context(), &contract, 1, &reference)
                .unwrap(),
            RecordingRecovery::Retired
        ));
        let range = commit.expect("same Owner IMAGE committed attributed original content");
        assert_eq!(
            (range.first_sequence, range.last_sequence, range.samples),
            (1, 1, 1)
        );
        let mut foreign_content = bytes.clone();
        foreign_content[0] ^= 1;
        assert!(identity
            .recording_commit_matches(&result.report, &encoded, &foreign_content)
            .is_none());
        let mut foreign_reference = encoded.clone();
        foreign_reference[0] ^= 1;
        assert!(identity
            .recording_commit_matches(&result.report, &foreign_reference, &bytes)
            .is_none());
    } else {
        assert!(acceptance.is_err());
        assert!(matches!(
            residence
                .recover(context(), &contract, 1, &reference)
                .unwrap(),
            RecordingRecovery::Pending(_)
        ));
        assert!(
            commit.is_none(),
            "generic JSON never claims recording Back commit"
        );
    }
    owner
        .inspect_current_member_carrier(&carrier.session_id)
        .unwrap();
    let files: Vec<_> = std::fs::read_dir(root.join("snapshots"))
        .unwrap()
        .map(|e| std::fs::read(e.unwrap().path()).unwrap())
        .collect();
    assert!(files
        .iter()
        .any(|file| file.windows(bytes.len()).any(|window| window == bytes)));
    assert_eq!(pending.content().as_bytes(), bytes);
    drop(result.report);
    std::fs::remove_dir_all(root).unwrap();
}
