use super::*;
use serde_json::json;
use std::{
    fs,
    os::unix::fs::DirBuilderExt,
    time::{SystemTime, UNIX_EPOCH},
};

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "conduit-creche-preflight-{}-{timestamp}",
            std::process::id()
        ));
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        Self(path)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn pinned_uf2_preflight_retains_only_verified_inputs() {
    const SOURCE: &str = include_str!("../../../../targets/rp2040/profiles/pico-w.host.conduit");
    const PAYLOAD: &[u8] = b"retained prior Make payload fixture";
    let root = Directory::new();
    let packages = conduit_workspace_make::package_set();
    let catalog = conduit_workspace_make::catalog();
    let configuration = conduit_host_make::check_host_configuration(
        conduit_host_make::parse_host_configuration_conduit(SOURCE).unwrap(),
        &catalog,
        &packages,
    )
    .unwrap();
    let (image, image_bytes) = conduit_host_make::build_host_image(
        configuration.profile().clone(),
        &catalog,
        &packages,
        &SporeOutputKind::Uf2,
        &conduit_host_make::BuildInputs {
            source_identity: "fixture/prior-make".into(),
            toolchain_available: true,
        },
    )
    .unwrap();
    let digest = |bytes: &[u8]| format!("sha256:{:x}", Sha256::digest(bytes));
    let payload_digest = digest(PAYLOAD);
    let aggregate = digest(
        format!("conduit.release/host-bundle-content@1\0firmware.uf2\0{payload_digest}\n")
            .as_bytes(),
    );
    let m = image.manifest;
    let release = serde_json::to_vec(&json!({
        "schema": "conduit.release/host-bundle@1",
        "target_id": m.target,
        "make_package_id": m.make_package_id,
        "output": "uf2",
        "builder_adapter": m.builder_adapter,
        "deployment_adapter": m.deployment_adapter,
        "source_identity": m.source_identity,
        "bundle_sha256": aggregate,
        "files": [{
            "path": "firmware.uf2",
            "bytes": PAYLOAD.len(),
            "sha256": payload_digest,
            "media_type": "application/x-uf2"
        }]
    }))
    .unwrap();
    let init = serde_json::from_value(json!({
        "slot_identity": "creche/slot",
        "maximum_evidence_bytes": 65536,
        "maximum_polls": 60000,
        "minimum_poll_interval_ms": 10,
        "image_manifest": root.0.join("image.json"),
        "image_manifest_sha256": digest(&image_bytes).strip_prefix("sha256:").unwrap(),
        "artifact": root.0.join("release.json"),
        "artifact_sha256": digest(&release).strip_prefix("sha256:").unwrap(),
        "host_configuration": root.0.join("pico.host.conduit"),
        "host_configuration_sha256": digest(SOURCE.as_bytes()).strip_prefix("sha256:").unwrap(),
        "maximum_artifact_bytes": 65536,
        "maximum_manifest_bytes": 65536,
        "package_directory": root.0,
    }))
    .unwrap();
    validate(&init).unwrap();
    assert!(prepare(&init).is_err());
    for (name, bytes) in [
        ("pico.host.conduit", SOURCE.as_bytes()),
        ("image.json", &image_bytes),
        ("release.json", &release),
        ("firmware.uf2", PAYLOAD),
    ] {
        fs::write(root.0.join(name), bytes).unwrap();
    }
    let slot = image_slot(&init).unwrap();
    assert_eq!(slot.pool.as_str(), "creche/slot");
    assert!(slot.preparation_bytes > slot.retained_bytes);
    let prepared = (slot.prepare)()
        .unwrap()
        .downcast::<std::sync::Arc<PreparedCreche>>()
        .ok()
        .unwrap();
    assert_eq!(prepared.slot_identity, "creche/slot");
    assert_eq!(prepared.release.image_content_digest(), aggregate);
    assert_eq!(
        prepared.configuration.configuration_id(),
        configuration.configuration_id()
    );
    assert_eq!(prepared.image_manifest, image_bytes);
    assert_eq!(prepared.image.manifest.output, SporeOutputKind::Uf2);
    assert_eq!(prepared.maximum_artifact_bytes, 65536);
    assert_eq!(prepared.limits.maximum_polls, 60000);
    assert!(prepared.package_directory.metadata().unwrap().is_dir());

    super::encounter::verify_package_production(&prepared);
    assert_eq!((&prepared.payload).stream_position().unwrap(), 0);

    // Replacement of the path cannot replace existing prepared custody.
    fs::rename(root.0.join("firmware.uf2"), root.0.join("earlier.uf2")).unwrap();
    fs::write(root.0.join("firmware.uf2"), b"tampered").unwrap();
    let mut bytes = Vec::new();
    (&prepared.payload)
        .take(PAYLOAD.len() as u64 + 1)
        .read_to_end(&mut bytes)
        .unwrap();
    assert_eq!(bytes, PAYLOAD);
    assert!(prepare(&init).is_err());
}
