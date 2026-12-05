//! Exercise the installed recovery client and Owner on a real pinned TLS socket.
use super::*;
use crate::durable_host::owner::Owner;
use crate::durable_host_control::environment_history_fixture::{
    serve_owner, FixtureIdentity, FixtureStop,
};
use conduit_body::MembershipCredential;
use conduit_core::HostAdvertisement;
use std::{
    fs,
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

pub(in crate::durable_host) fn recover_on_pinned_tls(
    owner: Owner,
    owner_root: &Path,
    producer_root: &Path,
    credential: &MembershipCredential,
    actual: &HostAdvertisement,
) {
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
    let fixture = producer_root.join("recording-recovery-process.json");
    fs::write(&fixture, serde_json::to_vec(&(actual, &encounter)).unwrap()).unwrap();
    std::thread::scope(|scope| {
        let exchange = scope.spawn(move || {
            let endpoint = owner_root.join("control.sock");
            let deadline = Instant::now() + Duration::from_secs(3);
            while !endpoint.exists() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(endpoint.exists());
            let mut producer = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "recording_recovery_producer_process"])
                .env("CONDUIT_RECORDING_RECOVERY_PROCESS", &fixture)
                .current_dir(producer_root)
                .spawn()
                .unwrap();
            let result = (|| {
                let mut line = listener
                    .accept_with_timeout(Duration::from_secs(3))
                    .map_err(|error| format!("accept recording fixture: {error:?}"))?;
                line.set_read_timeout(Some(Duration::from_secs(3)))
                    .map_err(|error| format!("set recording fixture deadline: {error:?}"))?;
                let frame = receive(&mut line)?;
                super::super::member_return::serve_current_member_fixture(
                    owner_root, &encounter, &listener, &mut line, frame,
                )
            })();
            if result.is_err() {
                let _ = producer.kill();
            }
            let status = producer.wait().unwrap();
            result.unwrap();
            assert!(status.success());
        });
        let served = serve_owner(
            owner_root,
            owner,
            None,
            FixtureIdentity {
                target_id: "fixture/recording-recovery".into(),
                image_content_digest: "fixture/recording-recovery".into(),
            },
            Duration::from_secs(15),
            Duration::from_secs(3),
            || Ok(exchange.is_finished()),
        )
        .unwrap();
        exchange.join().unwrap();
        assert_eq!(served.stop, FixtureStop::Requested);
    });
}

#[test]
#[ignore = "spawned by the selected Recorder acceptance fixture"]
fn recording_recovery_producer_process() {
    let fixture =
        std::path::PathBuf::from(std::env::var_os("CONDUIT_RECORDING_RECOVERY_PROCESS").unwrap());
    let (actual, encounter): (HostAdvertisement, MemberEncounter) =
        serde_json::from_slice(&fs::read(&fixture).unwrap()).unwrap();
    // The producer test installation may be deep enough to exceed sun_path.
    // Both producer endpoints use the same installed directory via its cwd.
    let root = Path::new(".");
    let descriptor = root.join("recovery-encounter.json");
    fs::write(&descriptor, serde_json::to_vec(&encounter).unwrap()).unwrap();
    crate::durable_host_control::ensure_secret(root).unwrap();
    let host = conduit_std_host::StdHost::from_advertisement(actual).unwrap();
    let runtime = crate::durable_host_control::DurableHostRuntime::new(
        "fixture/recording-producer".into(),
        "fixture/recording-producer".into(),
        host,
    );
    let finished = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let service = scope.spawn(|| {
            let stop = Instant::now() + Duration::from_secs(10);
            crate::durable_host_control::serve_with_test_foreground(root, runtime, &mut |_| {
                if finished.load(Ordering::Acquire) {
                    return Err("producer recovery fixture completed".into());
                }
                if Instant::now() >= stop {
                    return Err("producer recovery fixture outlived its deadline".into());
                }
                Ok(())
            })
        });
        let endpoint = root.join("control.sock");
        let deadline = Instant::now() + Duration::from_secs(3);
        while !endpoint.exists() && Instant::now() < deadline && !service.is_finished() {
            std::thread::sleep(Duration::from_millis(10));
        }
        if !endpoint.exists() {
            finished.store(true, Ordering::Release);
            panic!(
                "producer control socket did not start: {:?}",
                service.join().unwrap()
            );
        }
        let result =
            super::super::return_client::return_installed_member(root, &descriptor, true, true);
        finished.store(true, Ordering::Release);
        assert_eq!(
            service.join().unwrap().unwrap_err(),
            "producer recovery fixture completed"
        );
        result.unwrap();
    });
}
