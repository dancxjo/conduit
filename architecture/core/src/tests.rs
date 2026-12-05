use alloc::vec;

use super::{
    bind_active_play, bind_face, bind_sign, mandatory_sign_storage_requirement, BootId,
    ExpectedSign, HostId, PlacementId, PlanId, SignStorageBudget,
};

#[test]
fn mandatory_sign_budget_counts_items_and_identity_bytes_independently() {
    let sign = vec![
        ExpectedSign::PlanFragmentReceived,
        ExpectedSign::PlacementPrepared(PlacementId::from("abc")),
        ExpectedSign::PlanTerminal,
    ];
    assert_eq!(
        mandatory_sign_storage_requirement(&sign),
        Some(SignStorageBudget {
            item_capacity: 3,
            byte_capacity: 6,
        })
    );
}

#[test]
fn execution_identity_chain_keeps_plan_play_sign_and_face_distinct() {
    let plan_id = PlanId::from("plan/exact");
    let host_id = HostId::from("host/exact");
    let boot_id = BootId::from("boot/exact");
    let active = bind_active_play(&plan_id, &host_id, &boot_id, 7);
    let sign = bind_sign(&host_id, &boot_id, Some(&active.active_play_id), 11);
    let face = bind_face(
        &active.active_play_id,
        &PlacementId::from("placement/show"),
        3,
    );

    assert!(active.has_canonical_id());
    let mut stale = active.clone();
    stale.boot_id = "boot/stale".into();
    assert!(!stale.has_canonical_id());
    assert_eq!(active.plan_id, plan_id);
    assert_eq!(sign.active_play_id, Some(active.active_play_id.clone()));
    assert_eq!(face.active_play_id, active.active_play_id);
    assert_ne!(active.active_play_id.as_str(), plan_id.as_str());
    assert_ne!(sign.sign_id.as_str(), plan_id.as_str());
    assert_ne!(face.face_id.as_str(), plan_id.as_str());
    assert_ne!(sign.sign_id.as_str(), face.face_id.as_str());
    assert_ne!(
        bind_active_play(&plan_id, &host_id, &boot_id, 8).active_play_id,
        active.active_play_id
    );
    assert_ne!(
        bind_active_play(&plan_id, &host_id, &BootId::from("boot/restarted"), 7).active_play_id,
        active.active_play_id
    );
}

#[test]
fn identity_hex_keeps_canonical_lowercase_bytes() {
    let bytes: alloc::vec::Vec<u8> = (0..=255).collect();
    let expected: alloc::string::String = bytes
        .iter()
        .map(|byte| alloc::format!("{byte:02x}"))
        .collect();
    assert_eq!(super::hex_digest(&bytes), expected);
    assert_eq!(super::hex_digest(&[]), "");
    assert_eq!(
        super::hex_digest(&[0, 1, 15, 16, 127, 128, 255]),
        "00010f107f80ff"
    );
}
