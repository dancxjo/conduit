//! Verify a pinned peer's typed refusal and missing reply take different paths.
use super::*;
use conduit_core::OfferGeneration;
use conduit_std_host::secure_websocket::SecureWebSocketListener;
use std::{
    fs,
    net::{SocketAddr, TcpListener},
    thread,
};

#[test]
fn pinned_drive_distinguishes_member_refusal_from_unknown_reply() {
    verify_drive_reply(true);
    verify_drive_reply(false);
}

fn verify_drive_reply(refuse: bool) {
    const REFUSAL: &str = "fixture drive refused";
    let root = std::env::temp_dir().join(format!(
        "conduit-drive-disposition-{}-{refuse}",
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
        "source/drive-disposition".into(),
        "checked/drive-disposition".into(),
        1,
        "sign/held-born".into(),
    )
    .unwrap();
    let (_, wake) = body.wake(1, "sign/held-wake".into()).unwrap();
    let receipt = MemberFragmentPreparationReceipt {
        global_play: BodyPlayIdentity {
            active_play_id: "play/drive-disposition".into(),
            body_id: body.body_id,
            wake_id: wake.wake_id,
            plan_id: "plan/drive-disposition".into(),
            play_sequence: 1,
        },
        host_id: "host/drive-disposition".into(),
        boot_id: "boot/drive-disposition".into(),
        offer_generation: OfferGeneration(1),
        fragments: Vec::new(),
    };
    let expected = receipt.clone();
    let deadline = Duration::from_secs(5);
    let server = thread::spawn(move || {
        let mut peer = listener.accept_with_timeout(deadline).unwrap();
        peer.complete_bounded_input();
        let mut bytes = [0; 4096];
        let count = peer.receive_binary(&mut bytes).unwrap();
        let response = crate::host_rendezvous::wire_fixture_exchange(&bytes[..count], |command| {
            assert!(matches!(command, Command::DriveFragments {
                session_id: actual,
                receipt,
            } if actual == session_id && *receipt == expected));
            Ok(Reply::Refused {
                code: REFUSAL.into(),
            })
        })
        .unwrap();
        if refuse {
            peer.send_binary(&response).unwrap();
        }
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
        authenticated: None,
        pending_refresh: None,
        deadline_request: None,
        timeout: deadline,
        workspace: conduit_std_host::StdHost::new()
            .prepare_startup_member_control_workspace()
            .unwrap()
            .into_shared(),
    };
    let reply = carrier.drive_fragments(&receipt);
    if refuse {
        assert!(matches!(reply, Ok(DriveReply::Refused(code)) if code == REFUSAL));
    } else {
        assert!(matches!(reply, Err(error) if error == "startup control reply outcome unknown"));
    }
    server.join().unwrap();
    fs::remove_dir_all(root).unwrap();
}
