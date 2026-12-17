use super::*;
use std::{fs, io::Write, os::unix::fs::PermissionsExt};

#[test]
fn private_exact_selection_opens_only_the_named_loopback_socket() {
    let mut nonce = [0; 16];
    getrandom::fill(&mut nonce).unwrap();
    let root =
        std::env::temp_dir().join(format!("conduit-selected-tcp-{:x}", Sha256::digest(nonce)));
    let directory = root.join("body/member-cords");
    fs::create_dir_all(&directory).unwrap();
    let listener = bind_selected("127.0.0.1:0".parse().unwrap()).unwrap();
    let sink = listener.local_addr().unwrap();
    let source = StdHost::default();
    let mut peer = source.advertisement().clone();
    peer.host_id = "host/selected-tcp-peer".into();
    peer.boot_id = "boot/selected-tcp-peer".into();
    let mut offer = conduit_core::process_owned_line_offer_with_limits(
        "line/selected-tcp",
        "binding/selected-tcp",
        MEMBER_PROTECTED_TCP_BASE.into(),
        "base/selected-tcp",
        source.advertisement(),
        &peer,
        conduit_core::LinkLimits {
            maximum_in_flight_items: 1,
            maximum_payload_bytes: 32,
            maximum_buffered_bytes: 32,
            maximum_frame_bytes: 4096,
        },
    );
    offer.contract.security = LineSecurity::AuthenticatedEncrypted;
    let line = AdmittedLine::from(&offer);
    let file = directory.join(format!(
        "{:x}.json",
        Sha256::digest(line.binding.binding_id.as_str())
    ));
    let mut selected = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&file)
        .unwrap();
    serde_json::to_writer(
        &mut selected,
        &serde_json::json!({
            "line": line, "source_ip": "127.0.0.1", "sink": sink, "preshared_key": vec![7_u8; 32],
            "timeout_millis": 2_000, "maximum_payload_bytes": 1024,
            "maximum_frames_per_direction": 8, "maximum_bytes_per_direction": 8192,
        }),
    )
    .unwrap();
    selected.flush().unwrap();
    drop(selected);

    let selection = Selection::load(&root, &line).unwrap();
    let endpoint = RemoteEndpointId(0);
    let connection = selection
        .connect(
            endpoint,
            RemoteCordDirection::Egress,
            selection.policy(2000).unwrap(),
            None,
            Instant::now() + Duration::from_secs(2),
        )
        .unwrap();
    assert_eq!(connection.endpoint, endpoint);
    assert_eq!(connection.binding_id, line.binding.binding_id);
    assert_eq!(connection.base_instance_id, line.binding.base_instance_id);
    let accepted = selection
        .connect(
            endpoint,
            RemoteCordDirection::Ingress,
            selection.policy(2000).unwrap(),
            Some(listener),
            Instant::now() + Duration::from_secs(2),
        )
        .unwrap();
    assert_eq!(accepted.endpoint, endpoint);
    assert_eq!(accepted.binding_id, connection.binding_id);
    assert_eq!(accepted.base_instance_id, connection.base_instance_id);

    let mut foreign = line.clone();
    foreign.binding.base_instance_id = "base/foreign".into();
    assert!(Selection::load(&root, &foreign).is_err());
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(Selection::load(&root, &line).is_err());
    fs::remove_dir_all(root).unwrap();
}
