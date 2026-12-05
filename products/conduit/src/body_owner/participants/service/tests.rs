use super::*;
use conduit_body::{
    PortableSpawnAdmissionRequest, ResidentPlot, SpawnInvitationSecret,
    SPAWN_ADMISSION_REQUEST_SCHEMA,
};
use conduit_core::{BootId, CapabilityId, HostId, OfferGeneration};
use conduit_std_host::{StdHost, StdHostConfig};
use std::path::PathBuf;

const SOURCE: &str = "plot hello {\n show: face/text(\"Message\")\n \"Hello.\" >> show\n}.";
// Ed25519 public key for the deterministic test secret [7; 32].
const BROWSER_KEY: [u8; 32] = [
    0xea, 0x4a, 0x6c, 0x63, 0xe2, 0x9c, 0x52, 0x0a, 0xbe, 0xf5, 0x50, 0x7b, 0x13, 0x2e, 0xc5, 0xf9,
    0x95, 0x47, 0x76, 0xae, 0xbe, 0xbe, 0x7b, 0x92, 0x42, 0x1e, 0xea, 0x69, 0x14, 0x46, 0xd2, 0x2c,
];

fn host(id: &str, boot: &str) -> StdHost {
    StdHost::new_with_config(StdHostConfig {
        host_id: HostId::from(id),
        boot_id: BootId::from(boot),
        offer_generation: OfferGeneration(1),
    })
}

fn setup() -> (Owner, PathBuf, ResidentPlot) {
    let root = std::env::temp_dir().join(crate::durable_host::fresh_identity(
        "owner-browser-window",
        "service-test",
    ));
    std::fs::create_dir_all(&root).unwrap();
    let installation = crate::durable_host::Installation {
        schema: crate::durable_host::INSTALL_SCHEMA.into(),
        host_id: "host/owner-test".into(),
        release_source_identity: "source/test".into(),
        release_bundle_sha256: crate::durable_host::digest(b"bundle/test"),
        product_executable: "fixture-unused".into(),
        body_state: None,
        joined_body_state: None,
        selected_speech: None,
        selected_model: None,
        selected_host_configuration: None,
        selected_todo_checkpoint: None,
    };
    crate::durable_host::write_json_atomic(&root.join("installation.json"), &installation).unwrap();
    let plot = crate::plot_source::parse(SOURCE)
        .unwrap()
        .expand_entry_for_authoring()
        .unwrap();
    let resident = ResidentPlot::new(
        plot.expanded.source_document_id.clone(),
        plot.expanded.checked_plot_id.clone(),
    );
    let mut owner = Owner::open(
        host("host/owner-test", "boot/owner/first"),
        resident.clone(),
        None,
        "Same Body",
    )
    .unwrap();
    owner.persist(&root).unwrap();
    (owner, root, resident)
}

fn advertise(owner: &mut Owner, window_id: &str) -> conduit_body::AdmissionChallenge {
    let advertisement = host("host/browser-test", "boot/browser/first")
        .advertisement()
        .clone();
    let result = owner
        .browser_begin(
            window_id,
            &LinkBindingId::from("line/test/browser"),
            In::Advertise {
                protocol: PROTOCOL,
                advertisement,
                friendly_label: "Browser test".into(),
                verifying_key: BROWSER_KEY.to_vec(),
                freshness_sequence: 1,
            },
            512,
        )
        .unwrap();
    let Out::Challenge { challenge, .. } = result else {
        panic!("expected ambient challenge")
    };
    challenge
}

#[path = "route_tests.rs"]
mod route_tests;
#[cfg(unix)]
#[path = "terminal_transition_tests.rs"]
mod terminal_transition_tests;

#[path = "native_face_reseal_tests.rs"]
mod native_face_reseal_tests;
#[path = "native_route_tests.rs"]
mod native_route_tests;

#[test]
fn current_browser_window_discloses_only_requested_planning_offer_detail() {
    let (mut owner, root, _) = setup();
    let browser = host("host/browser-test", "boot/browser/first")
        .advertisement()
        .clone();
    let capability = browser.capabilities[0].capability_id.clone();
    let authorized = owner
        .browser_authorize_window("host/browser-test", Some(BROWSER_KEY), 10_000)
        .unwrap();
    let challenge = advertise(&mut owner, &authorized.window_id);
    let secret = SpawnInvitationSecret::from_csprng_bytes([7; 32]).unwrap();
    let snapshot = owner
        .browser_complete(
            &root,
            &authorized.window_id,
            In::AmbientProof {
                protocol: PROTOCOL,
                admission_id: challenge.admission_id.clone(),
                body_id: challenge.body_id.clone(),
                host_id: challenge.host_id.clone(),
                boot_id: challenge.boot_id.clone(),
                nonce: challenge.nonce.to_vec(),
                signature: secret.sign(&challenge.signing_transcript()).to_vec(),
            },
        )
        .unwrap();
    assert_eq!(
        authorized.presence_maximum_millis,
        MAX_BROWSER_PRESENCE_MILLIS
    );
    assert!(
        authorized.presence_maximum_millis >= 30 * 60_000,
        "the finite browser carrier must admit a complete selected-speaker nonvisual reading"
    );
    owner.pending_browser.as_mut().unwrap().deadline = Instant::now() - Duration::from_millis(1);
    assert!(owner
        .session
        .evidence()
        .membership
        .parts
        .iter()
        .any(|part| part.part_id == snapshot.credential.part_id && part.current.is_some()));
    assert!(snapshot.offer.capabilities.is_empty());
    let request = OfferDisclosureRequest {
        stage: OfferDisclosureStage::Planning,
        capability_ids: vec![capability.clone()],
        resource_pool_ids: vec![],
    };
    let detailed = owner
        .browser_planning_offer(&authorized.window_id, &snapshot.credential, &request)
        .unwrap();
    assert_eq!(detailed.stage, OfferDisclosureStage::Planning);
    assert_eq!(detailed.proof_class, RemoteProofClass::SelfReported);
    assert_eq!(detailed.host_id, snapshot.credential.host_id);
    assert_eq!(detailed.boot_id, snapshot.credential.boot_id);
    assert_eq!(detailed.offer_generation, browser.offer_generation);
    assert_eq!(detailed.capabilities.len(), 1);
    assert_eq!(detailed.capabilities[0].capability_id, capability);
    assert!(detailed.capability_summary.is_empty());
    assert!(owner
        .browser_begin(
            &authorized.window_id,
            &LinkBindingId::from("line/test/second-browser"),
            In::Advertise {
                protocol: PROTOCOL,
                advertisement: browser.clone(),
                friendly_label: "Late browser".into(),
                verifying_key: BROWSER_KEY.to_vec(),
                freshness_sequence: 2,
            },
            512,
        )
        .is_err());
    let mut unknown = request.clone();
    unknown.capability_ids = vec![CapabilityId::from("capability/unknown")];
    assert_eq!(
        owner.browser_planning_offer(&authorized.window_id, &snapshot.credential, &unknown),
        Err("unknown-capability".into())
    );
    let mut premature = request.clone();
    premature.stage = OfferDisclosureStage::AdmittedMembership;
    assert_eq!(
        owner.browser_planning_offer(&authorized.window_id, &snapshot.credential, &premature),
        Err("invalid-offer-request".into())
    );
    let mut altered = snapshot.credential.clone();
    altered.issued_at_millis += 1;
    assert_eq!(
        owner.browser_planning_offer(&authorized.window_id, &altered, &request),
        Err("credential-mismatch".into())
    );
    let WindowState::Active {
        presence_deadline, ..
    } = &mut owner.pending_browser.as_mut().unwrap().state
    else {
        panic!("expected admitted presence")
    };
    *presence_deadline = Instant::now() - Duration::from_millis(1);
    assert_eq!(
        owner.browser_planning_offer(&authorized.window_id, &snapshot.credential, &request),
        Err("window-not-active".into())
    );
    owner
        .browser_leave(&root, &authorized.window_id, &snapshot.credential)
        .unwrap();
    assert!(owner
        .session
        .evidence()
        .membership
        .parts
        .iter()
        .any(|part| part.part_id == snapshot.credential.part_id && part.current.is_none()));
    assert!(owner
        .browser_begin(
            &authorized.window_id,
            &LinkBindingId::from("line/test/late-browser"),
            In::Advertise {
                protocol: PROTOCOL,
                advertisement: browser,
                friendly_label: "Late browser".into(),
                verifying_key: BROWSER_KEY.to_vec(),
                freshness_sequence: 2,
            },
            512,
        )
        .is_err());
    owner
        .browser_cancel_window(&root, &authorized.window_id)
        .unwrap();
    assert_eq!(
        owner.browser_planning_offer(&authorized.window_id, &snapshot.credential, &request),
        Err("window-not-active".into())
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn signed_browser_proof_uses_latest_owner_after_interleaved_native_admission() {
    let (mut owner, root, _) = setup();
    let authorized = owner
        .browser_authorize_window("host/browser-test", Some(BROWSER_KEY), 10_000)
        .unwrap();
    let challenge = advertise(&mut owner, &authorized.window_id);
    assert!(
        owner.admissions.is_none(),
        "unfinished browser challenge must stay ephemeral"
    );

    let invitation = owner.issue_invitation(&root, 60, None).unwrap();
    let native = host("host/native-test", "boot/native/first")
        .advertisement()
        .clone();
    let secret = SpawnInvitationSecret::from_csprng_bytes(invitation.secret).unwrap();
    let request = PortableSpawnAdmissionRequest {
        schema: SPAWN_ADMISSION_REQUEST_SCHEMA.into(),
        invitation_id: invitation.claim.invitation_id.clone(),
        body_id: invitation.claim.body_id.clone(),
        host_advertisement: native.clone(),
        nonce: invitation.claim.nonce,
        signature: secret
            .sign(&invitation.claim.signing_transcript(
                &native.host_id,
                &native.boot_id,
                native.offer_generation,
            ))
            .to_vec(),
        membership_admitted: false,
        plan_created: false,
        play_created: false,
    };
    let native_receipt = owner
        .admit_invited(&root, request, "host/native-test")
        .unwrap();
    let browser_secret = SpawnInvitationSecret::from_csprng_bytes([7; 32]).unwrap();
    let snapshot = owner
        .browser_complete(
            &root,
            &authorized.window_id,
            In::AmbientProof {
                protocol: PROTOCOL,
                admission_id: challenge.admission_id.clone(),
                body_id: challenge.body_id.clone(),
                host_id: challenge.host_id.clone(),
                boot_id: challenge.boot_id.clone(),
                nonce: challenge.nonce.to_vec(),
                signature: browser_secret
                    .sign(&challenge.signing_transcript())
                    .to_vec(),
            },
        )
        .unwrap();
    assert_eq!(snapshot.biography.membership.parts.len(), 3);
    assert_eq!(
        snapshot.credential.host_id,
        HostId::from("host/browser-test")
    );
    assert!(snapshot
        .biography
        .membership
        .parts
        .iter()
        .any(|part| part.part_id == native_receipt.credential.part_id
            && part
                .current
                .as_ref()
                .is_some_and(|current| current.host_id == native.host_id
                    && current.boot_id == native.boot_id)));
    // Simulate a worker terminating after proof but before ordinary leave.
    owner
        .browser_cancel_window(&root, &authorized.window_id)
        .unwrap();
    assert!(owner
        .session
        .evidence()
        .membership
        .parts
        .iter()
        .any(|part| part.part_id == native_receipt.credential.part_id && part.current.is_some()));
    assert!(owner
        .session
        .evidence()
        .membership
        .parts
        .iter()
        .any(|part| part.part_id == snapshot.credential.part_id && part.current.is_none()));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn aborted_challenge_is_not_retained_across_service_restart() {
    let (mut owner, root, resident) = setup();
    let authorized = owner
        .browser_authorize_window("host/browser-test", Some(BROWSER_KEY), 10_000)
        .unwrap();
    let first = advertise(&mut owner, &authorized.window_id);
    owner.browser_abort(&authorized.window_id).unwrap();
    owner
        .browser_cancel_window(&root, &authorized.window_id)
        .unwrap();
    let mut resumed = Owner::open(
        host("host/owner-test", "boot/owner/second"),
        resident,
        Some(owner.session.evidence().clone()),
        "ignored",
    )
    .unwrap();
    resumed.restore_execution(&root).unwrap();
    let second = resumed
        .browser_authorize_window("host/browser-test", Some(BROWSER_KEY), 10_000)
        .unwrap();
    let next = advertise(&mut resumed, &second.window_id);
    assert_ne!(first.nonce, next.nonce);
    assert!(resumed
        .admissions
        .as_ref()
        .is_none_or(|manager| manager.receipts.is_empty()));
    std::fs::remove_dir_all(root).unwrap();
}

#[path = "capacity_refusal_tests.rs"]
mod capacity_refusal_tests;

#[path = "receipt_custody_tests.rs"]
mod receipt_custody_tests;

#[test]
fn expired_browser_window_allows_replacement_before_its_worker_cleans_up() {
    let (mut owner, root, _) = setup();
    let first = owner
        .browser_authorize_window("host/browser-first", Some(BROWSER_KEY), 10_000)
        .unwrap();
    assert!(owner
        .browser_authorize_window("host/browser-next", Some(BROWSER_KEY), 10_000)
        .is_err());

    owner.pending_browser.as_mut().unwrap().deadline = Instant::now();
    let next = owner
        .browser_authorize_window("host/browser-next", Some(BROWSER_KEY), 10_000)
        .unwrap();
    assert_ne!(next.window_id, first.window_id);
    assert!(owner
        .browser_cancel_window(&root, &first.window_id)
        .is_err());
    assert_eq!(owner.pending_browser.as_ref().unwrap().id, next.window_id);
    owner.browser_cancel_window(&root, &next.window_id).unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(all(target_os = "linux", feature = "native-display"))]
#[path = "current_native_desktop_tests.rs"]
mod current_native_desktop_tests;
