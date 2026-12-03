use super::*;
fn request() -> OwnerFaceSnapshotRequest {
    OwnerFaceSnapshotRequest {
        schema: OWNER_FACE_REQUEST_SCHEMA.into(),
        credential_id: "credential/member".into(),
        body_id: serde_json::from_str("\"body/shared\"").unwrap(),
        part_id: serde_json::from_str("\"part/member\"").unwrap(),
        host_id: "host/member".into(),
        boot_id: "boot/current".into(),
        last_seen_revision: None,
        last_seen_identity: None,
    }
}
fn grant() -> Grant {
    Grant {
        schema: "conduit.body/native-owner-return-grant@1".into(),
        token: [7; 32],
        credential_id: "credential/member".into(),
        body_id: "body/shared".into(),
        part_id: "part/member".into(),
        host_id: "host/member".into(),
        boot_id: "boot/current".into(),
        remaining_millis: 60_000,
        maximum_actions: 4,
    }
}
#[test]
fn native_grant_requires_exact_scope_and_finite_owner_limits() {
    let request = request();
    let mut grant = grant();
    assert!(validate_grant(&grant, &request).is_ok());
    grant.boot_id = "boot/replaced".into();
    assert!(validate_grant(&grant, &request).is_err());
    grant.boot_id = request.boot_id.as_str().into();
    for duration in [0, 60_001] {
        grant.remaining_millis = duration;
        assert!(validate_grant(&grant, &request).is_err());
    }
    grant.remaining_millis = 1;
    for actions in [0, 5] {
        grant.maximum_actions = actions;
        assert!(validate_grant(&grant, &request).is_err());
    }
}
