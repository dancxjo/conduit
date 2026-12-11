//! A fixture peer holds one exact Drive reply while the owner polls.
use super::*;
use crate::durable_host_control::startup_member::FragmentRunProgress;
use conduit_core::OfferGeneration;
use conduit_std_host::secure_websocket::SecureWebSocketListener;
use std::{
    fs,
    net::{SocketAddr, TcpListener},
    sync::mpsc,
    thread,
};

#[test]
fn pinned_carrier_polls_without_resent_drive_while_reply_is_held() {
    verify_held_drive_reply(false);
}

#[test]
fn pinned_carrier_delivers_original_drive_refusal_without_resending() {
    verify_held_drive_reply(true);
}

fn verify_held_drive_reply(refuse: bool) {
    const REFUSAL: &str = "fixture drive refused";
    let root = std::env::temp_dir().join(format!(
        "conduit-held-drive-{}-{refuse}",
        std::process::id()
    ));
    fs::create_dir(&root).unwrap();
    let identity = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let certificate = root.join("certificate.pem");
    let key = root.join("private-key.pem");
    fs::write(&certificate, identity.cert.pem()).unwrap();
    fs::write(&key, identity.signing_key.serialize_pem()).unwrap();
    let reservation = TcpListener::bind("0.0.0.0:0").unwrap();
    let bind_address = reservation.local_addr().unwrap();
    drop(reservation);
    let listener =
        SecureWebSocketListener::bind(bind_address, &certificate, &key, 4096, true).unwrap();
    let address = SocketAddr::from(([127, 0, 0, 1], listener.local_addr().unwrap().port()));
    let pin = listener.certificate_binding_sha256();
    let session_id = [17; 32];
    let body = conduit_body::Body::born(
        "source/held-drive".into(),
        "checked/held-drive".into(),
        1,
        "sign/held-born".into(),
    )
    .unwrap();
    let (_, wake) = body.wake(1, "sign/held-wake".into()).unwrap();
    let receipt = MemberFragmentPreparationReceipt {
        global_play: BodyPlayIdentity {
            active_play_id: "play/held-drive".into(),
            body_id: body.body_id,
            wake_id: wake.wake_id,
            plan_id: "plan/held-drive".into(),
            play_sequence: 1,
        },
        host_id: "host/held-drive".into(),
        boot_id: "boot/held-drive".into(),
        offer_generation: OfferGeneration(1),
        fragments: Vec::new(),
    };
    let expected = receipt.clone();
    let (received, first) = mpsc::sync_channel(1);
    let (release, gate) = mpsc::sync_channel(1);
    let deadline = Duration::from_secs(5);
    let server = thread::spawn(move || {
        let mut peer = listener.accept_with_timeout(deadline).unwrap();
        peer.complete_bounded_input();
        let mut bytes = [0; 4096];
        let count = peer.receive_binary(&mut bytes).unwrap();
        let response = crate::host_rendezvous::wire_fixture_exchange(&bytes[..count], |command| {
            match command {
                Command::DriveFragments {
                    session_id: actual,
                    receipt,
                } if actual == session_id && *receipt == expected => {}
                _ => panic!("fixture expected one Drive with the original receipt"),
            }
            received.send(()).unwrap();
            gate.recv_timeout(deadline).unwrap();
            if refuse {
                return Ok(Reply::Refused {
                    code: REFUSAL.into(),
                });
            }
            Ok(Reply::FragmentRunProgress {
                receipt: Box::new(expected),
                progress: FragmentRunProgress {
                    progressed: true,
                    kernels_drained: false,
                    cords_terminal: false,
                    pressured: false,
                },
            })
        })
        .unwrap();
        peer.set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        assert!(
            matches!(
                peer.receive_binary(&mut bytes),
                Err(
                    conduit_std_host::secure_websocket::SecureWebSocketError::Transport(
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut,
                    )
                )
            ),
            "an additional Drive arrived before the original reply"
        );
        peer.send_binary(&response).unwrap();
    });
    let mut carrier = Carrier {
        line: SecureWebSocketClientLine::connect_pinned(
            address,
            &format!("wss://localhost:{}/conduit", address.port()),
            "localhost",
            pin,
            deadline,
            4096,
        )
        .unwrap(),
        session_id,
        offer_digest: [0; 32],
        transport_binding: pin,
        deadline_request: None,
        timeout: deadline,
        workspace: conduit_std_host::StdHost::new()
            .prepare_startup_member_control_workspace()
            .unwrap()
            .into_shared(),
    };
    carrier.send_fragment_drive(&receipt).unwrap();
    first.recv_timeout(deadline).unwrap();
    for _ in 0..4 {
        assert!(carrier.poll_fragment_drive(&receipt).unwrap().is_none());
    }
    release.send(()).unwrap();
    let until = Instant::now() + deadline;
    loop {
        assert!(Instant::now() < until, "original Drive reply was lost");
        if let Some(reply) = carrier.poll_fragment_drive(&receipt).unwrap() {
            match (refuse, reply) {
                (true, DriveReply::Refused(code)) => assert_eq!(code, REFUSAL),
                (false, DriveReply::Progress(progress)) => {
                    assert!(progress.progressed && !progress.kernels_drained);
                }
                _ => panic!("the carrier changed the original Drive reply disposition"),
            }
            break;
        }
    }
    server.join().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn full_reference_host_hello_preserves_the_joined_control_limit() {
    use conduit_std_host::body_execution::{
        STARTUP_MEMBER_CONTROL_FRAME_BYTES, STARTUP_MEMBER_HOST_OBSERVATION_BYTES,
    };

    let root =
        std::env::temp_dir().join(format!("conduit-rich-member-hello-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let identity = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let certificate = root.join("certificate.pem");
    let key = root.join("private-key.pem");
    fs::write(&certificate, identity.cert.pem()).unwrap();
    fs::write(&key, identity.signing_key.serialize_pem()).unwrap();
    let reserve = TcpListener::bind("0.0.0.0:0").unwrap();
    let bound = reserve.local_addr().unwrap();
    drop(reserve);
    let listener = SecureWebSocketListener::bind(
        bound,
        &certificate,
        &key,
        STARTUP_MEMBER_HOST_OBSERVATION_BYTES as u32,
        true,
    )
    .unwrap();
    let address = SocketAddr::from(([127, 0, 0, 1], listener.local_addr().unwrap().port()));
    let pin = listener.certificate_binding_sha256();
    let host = conduit_std_host::StdHost::new();
    let actual = host.advertisement().clone();
    let expected_digest: [u8; 32] =
        sha2::Sha256::digest(serde_json::to_vec(&actual).unwrap()).into();
    #[derive(Serialize)]
    struct HostEnvelope<'a> {
        kind: &'static str,
        protocol: u16,
        friendly_label: &'static str,
        target_id: &'static str,
        image_content_digest: &'static str,
        advertisement: &'a conduit_core::HostAdvertisement,
        lines: [&'static str; 1],
    }
    let observed = serde_json::to_vec(&HostEnvelope {
        kind: "host",
        protocol: 1,
        friendly_label: "Fixture",
        target_id: "std/x86_64/computer",
        image_content_digest: "fixture-image",
        advertisement: &actual,
        lines: ["conduit-line/authenticated-tls-stream@1"],
    })
    .unwrap();
    assert!(observed.len() > STARTUP_MEMBER_CONTROL_FRAME_BYTES);
    let (sent, allow) = mpsc::sync_channel(1);
    let deadline = Duration::from_secs(5);
    let server = thread::spawn(move || {
        let mut peer = listener.accept_with_timeout(deadline).unwrap();
        peer.complete_bounded_input();
        let mut hello = [0; 1024];
        let count = peer.receive_binary(&mut hello).unwrap();
        let wire: serde_json::Value = serde_json::from_slice(&hello[..count]).unwrap();
        assert_eq!(wire["kind"], "hello");
        assert_eq!(wire["protocol"], 1);
        peer.send_binary(&observed).unwrap();
        allow.recv_timeout(deadline).unwrap();
        peer.send_binary(&vec![0; STARTUP_MEMBER_CONTROL_FRAME_BYTES + 1])
            .unwrap();
    });
    let mut carrier = Carrier {
        line: SecureWebSocketClientLine::connect_pinned(
            address,
            &format!("wss://localhost:{}/conduit", address.port()),
            "localhost",
            pin,
            deadline,
            STARTUP_MEMBER_HOST_OBSERVATION_BYTES as u32,
        )
        .unwrap(),
        session_id: [17; 32],
        offer_digest: [0; 32],
        transport_binding: pin,
        deadline_request: None,
        timeout: deadline,
        workspace: host
            .prepare_startup_member_control_workspace()
            .unwrap()
            .into_shared(),
    };
    let mut observation = host.prepare_startup_member_host_observation().unwrap();
    let mut secret = [19; 32];
    assert_eq!(
        carrier
            .hello(&mut secret, &actual, observation.buffer())
            .unwrap(),
        expected_digest
    );
    assert_eq!(secret, [0; 32]);
    carrier
        .line
        .restrict_message_bound(STARTUP_MEMBER_CONTROL_FRAME_BYTES)
        .unwrap();
    sent.send(()).unwrap();
    assert!(matches!(
        carrier.line.receive_binary(observation.buffer()),
        Err(conduit_std_host::secure_websocket::SecureWebSocketError::OversizedMessage)
    ));
    server.join().unwrap();
    fs::remove_dir_all(root).unwrap();
}
