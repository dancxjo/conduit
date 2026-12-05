//! Exercise the installed recovery client and Owner on a real pinned TLS socket.
use super::*;
use crate::durable_host::owner::Owner;
use conduit_body::MembershipCredential;
use conduit_core::{HostAdvertisement, LineSecurity};
use std::{cell::RefCell, fs};

pub(in crate::durable_host) fn recover_on_pinned_tls(
    owner: &mut Owner,
    owner_root: &Path,
    producer_root: &Path,
    credential: &MembershipCredential,
    actual: &HostAdvertisement,
) -> (ActivePlayId, [u8; 64]) {
    let rcgen::CertifiedKey { cert, signing_key } =
        rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]).unwrap();
    let certificate = owner_root.join("recovery-fixture-cert.pem");
    let private_key = owner_root.join("recovery-fixture-key.pem");
    fs::write(&certificate, cert.pem()).unwrap();
    fs::write(&private_key, signing_key.serialize_pem()).unwrap();
    let reserved = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
    let bind = reserved.local_addr().unwrap();
    drop(reserved);
    let listener = SecureWebSocketListener::bind(
        bind,
        &certificate,
        &private_key,
        MAXIMUM_ROUTE_FRAME_BYTES as u32,
        true,
    )
    .unwrap();
    let candidate = RendezvousCandidate {
        candidate_id: "candidate/recording-recovery-tls".into(),
        line_family: RendezvousLineFamily::AuthenticatedTlsStream,
        reachability: format!("wss://127.0.0.1:{}/member", bind.port()),
        authentication: RendezvousAuthentication {
            server_identity: "127.0.0.1".into(),
            transport_binding_sha256: listener.certificate_binding_sha256(),
        },
        expires_at_millis: current_time_millis().unwrap() + 10_000,
        maximum_attempts: 1,
        attempt_timeout_millis: 3_000,
    };
    let encounter = MemberEncounter {
        schema: super::super::member_return::MEMBER_ROUTE_SCHEMA.into(),
        body_id: credential.body_id.clone(),
        part_id: credential.part_id.clone(),
        host_id: credential.host_id.clone(),
        candidate,
    };
    let owner = RefCell::new(owner);
    std::thread::scope(|scope| {
        let client = scope.spawn(|| {
            super::super::return_client::return_on_actual_host(
                producer_root,
                actual,
                &encounter,
                true,
            )
        });
        let mut line = listener
            .accept_with_timeout(Duration::from_secs(3))
            .unwrap();
        line.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let frame = receive(&mut line).unwrap();
        let (_, session, expiry) = super::super::member_return::serve_current_member_fixture(
            &encounter,
            &mut line,
            frame,
            |credential, actual, label, expires| {
                owner.borrow_mut().begin_current_member_carrier(
                    &credential,
                    &actual,
                    label,
                    LineSecurity::AuthenticatedEncrypted,
                    expires,
                    128,
                )
            },
            |challenge, signature| {
                owner
                    .borrow_mut()
                    .complete_current_member_carrier(&challenge, signature)
            },
            |session| owner.borrow_mut().retire_current_member_carrier(&session),
        )
        .unwrap();
        let mut bytes = vec![0; MAXIMUM_PUBLISH_FRAME];
        let length = line.receive_binary(&mut bytes).unwrap();
        let mut acceptance = None;
        assert!(serve_with_recovery(
            &mut line,
            owner_root,
            &session,
            expiry,
            &bytes[..length],
            |payload, signature| {
                let result = owner.borrow().recover_member_recording_acceptance(
                    owner_root,
                    &session,
                    payload.as_bytes(),
                    &signature,
                )?;
                acceptance = Some(result.clone());
                Ok(result)
            },
        )
        .unwrap());
        assert!(client.join().unwrap().unwrap() == *credential);
        owner
            .borrow_mut()
            .retire_current_member_carrier(&session)
            .unwrap();
        acceptance.unwrap()
    })
}
