//! Exercise the installed recovery client and Owner on a real pinned TLS socket.
use super::*;
use crate::durable_host::owner::Owner;
use crate::durable_host_control::environment_history_fixture::{
    serve_owner, FixtureIdentity, FixtureStop,
};
use conduit_body::MembershipCredential;
use conduit_core::HostAdvertisement;
use conduit_dht11_observation::{
    recording::{PendingRecordingSnapshot, RecordingContext},
    ObservationContract,
};
use std::{
    fs,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Instant,
};

pub(in crate::durable_host) fn recover_on_pinned_tls(
    owner: Owner,
    owner_root: &Path,
    producer_root: &Path,
    credential: &MembershipCredential,
    actual: &HostAdvertisement,
) {
    run_on_pinned_tls(
        owner,
        owner_root,
        producer_root,
        credential,
        actual,
        None,
        false,
    );
}

pub(in crate::durable_host) fn verify_retirement_refusal_on_pinned_tls(
    owner: Owner,
    owner_root: &Path,
    producer_root: &Path,
    credential: &MembershipCredential,
    actual: &HostAdvertisement,
) -> Owner {
    let generation = producer_root.join("body/recording-generation.json");
    let before = fs::read(&generation).unwrap();
    let candidate = generation.with_extension("tmp");
    fs::create_dir(&candidate).unwrap();
    let owner = run_on_pinned_tls(
        owner,
        owner_root,
        producer_root,
        credential,
        actual,
        None,
        true,
    );
    fs::remove_dir(candidate).unwrap();
    assert_eq!(fs::read(generation).unwrap(), before);
    owner
}

#[derive(Serialize, Deserialize)]
pub(in crate::durable_host) struct PublicationFixture {
    plan: conduit_core::PlanId,
    play: ActivePlayId,
    reference: Vec<u8>,
    content: String,
    samples: usize,
    interrupt_receipt: bool,
}

impl PublicationFixture {
    pub(in crate::durable_host) fn new(
        context: RecordingContext<'_>,
        pending: &PendingRecordingSnapshot,
    ) -> Self {
        Self {
            plan: context.plan.clone(),
            play: context.play.clone(),
            reference: pending.expected_reference().to_vec(),
            content: pending.content().into(),
            samples: pending.sample_count(),
            interrupt_receipt: false,
        }
    }

    pub(in crate::durable_host) fn interrupt_receipt(mut self) -> Self {
        self.interrupt_receipt = true;
        self
    }

    fn publish(
        self,
        root: &Path,
        actual: &HostAdvertisement,
        encounter: &MemberEncounter,
    ) -> Result<(), String> {
        let context = || RecordingContext {
            host: &actual.host_id,
            boot: &actual.boot_id,
            plan: &self.plan,
            play: &self.play,
        };
        let reference = conduit_core::BoundedResourceRef::decode(&self.reference)
            .map_err(|error| format!("fixture reference: {error:?}"))?;
        let pending = PendingRecordingSnapshot::recover(
            context(),
            &ObservationContract::prepare().unwrap(),
            self.samples,
            &reference,
            &self.reference,
            &self.content,
        )
        .map_err(|error| format!("fixture generation: {error:?}"))?;
        if self.interrupt_receipt {
            let result = super::publish_pending_with_receipt(
                root,
                actual,
                encounter,
                context(),
                &pending,
                None,
                true,
            )?;
            if result.is_some() {
                return Err(
                    "fixture expected a newly published recording without a receipt".into(),
                );
            }
            Ok(())
        } else {
            super::publish_pending(root, actual, encounter, context(), &pending, None).map(|_| ())
        }
    }
}

pub(in crate::durable_host) fn run_on_pinned_tls(
    owner: Owner,
    owner_root: &Path,
    producer_root: &Path,
    credential: &MembershipCredential,
    actual: &HostAdvertisement,
    publication: Option<PublicationFixture>,
    expect_retirement_refusal: bool,
) -> Owner {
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
    let interrupt_receipt = publication
        .as_ref()
        .is_some_and(|item| item.interrupt_receipt);
    let fixture = producer_root.join("recording-recovery-process.json");
    fs::write(
        &fixture,
        serde_json::to_vec(&(actual, &encounter, publication, expect_retirement_refusal)).unwrap(),
    )
    .unwrap();
    std::thread::scope(|scope| {
        seed_stale_control_socket(owner_root);
        let (ready, started) = mpsc::sync_channel(1);
        let mut ready = Some(ready);
        let exchange = scope.spawn(move || {
            started
                .recv_timeout(Duration::from_secs(3))
                .expect("Owner control actor did not start");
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
            if result.is_err() && !interrupt_receipt {
                let _ = producer.kill();
            }
            let status = producer.wait().unwrap();
            if interrupt_receipt {
                // The producer deliberately closed after sending the signed
                // payload. The caller must independently verify the committed
                // receipt before attempting the normal recovery route.
                if let Err(error) = result {
                    assert_eq!(error, "send:Transport(BrokenPipe)");
                }
            } else {
                result.unwrap();
            }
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
            || {
                if let Some(ready) = ready.take() {
                    ready
                        .send(())
                        .map_err(|_| "Recorder Owner test client departed")?;
                }
                Ok(exchange.is_finished())
            },
        )
        .unwrap();
        exchange.join().unwrap();
        assert_eq!(served.stop, FixtureStop::Requested);
        served.owner
    })
}

#[test]
#[ignore = "spawned by the selected Recorder acceptance fixture"]
fn recording_recovery_producer_process() {
    let fixture =
        std::path::PathBuf::from(std::env::var_os("CONDUIT_RECORDING_RECOVERY_PROCESS").unwrap());
    let (actual, encounter, publication, expect_retirement_refusal): (
        HostAdvertisement,
        MemberEncounter,
        Option<PublicationFixture>,
        bool,
    ) = serde_json::from_slice(&fs::read(&fixture).unwrap()).unwrap();
    // The producer test installation may be deep enough to exceed sun_path.
    // Both producer endpoints use the same installed directory via its cwd.
    let root = Path::new(".");
    if let Some(publication) = publication {
        publication.publish(root, &actual, &encounter).unwrap();
        return;
    }
    let descriptor = root.join("recovery-encounter.json");
    fs::write(&descriptor, serde_json::to_vec(&encounter).unwrap()).unwrap();
    crate::durable_host_control::ensure_secret(root).unwrap();
    let host = conduit_std_host::StdHost::from_advertisement(actual).unwrap();
    let runtime = crate::durable_host_control::DurableHostRuntime::new(
        "fixture/recording-producer".into(),
        "fixture/recording-producer".into(),
        host,
    );
    seed_stale_control_socket(root);
    let finished = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let (ready, started) = mpsc::sync_channel(1);
        let mut ready = Some(ready);
        let finished_for_service = &finished;
        let service = scope.spawn(move || {
            let stop = Instant::now() + Duration::from_secs(10);
            crate::durable_host_control::serve_with_test_foreground(root, runtime, &mut |_| {
                if let Some(ready) = ready.take() {
                    ready
                        .send(())
                        .map_err(|_| "Recorder producer test client departed")?;
                }
                if finished_for_service.load(Ordering::Acquire) {
                    return Err("producer recovery fixture completed".into());
                }
                if Instant::now() >= stop {
                    return Err("producer recovery fixture outlived its deadline".into());
                }
                Ok(())
            })
        });
        if let Err(error) = started.recv_timeout(Duration::from_secs(3)) {
            finished.store(true, Ordering::Release);
            panic!(
                "producer control actor did not start: {error}: {:?}",
                service.join().unwrap()
            );
        }
        let result = if let Some(binary) = std::env::var_os("CONDUIT_RECORDING_PROOF_BIN") {
            let output = std::process::Command::new(binary)
                .args(["body", "return", "--state-dir", ".", "--descriptor"])
                .arg(&descriptor)
                .args(["--authorize-return", "--recover-recording"])
                .output()
                .unwrap();
            if output.status.success() {
                Ok(())
            } else {
                Err(String::from_utf8_lossy(&output.stderr).into_owned())
            }
        } else {
            super::super::return_client::return_installed_member(root, &descriptor, true, true)
        };
        finished.store(true, Ordering::Release);
        assert_eq!(
            service.join().unwrap().unwrap_err(),
            "producer recovery fixture completed"
        );
        if expect_retirement_refusal {
            let error = result.unwrap_err();
            assert!(error.contains("os error 21"), "{error}");
        } else {
            result.unwrap();
        }
    });
}

// A prior service can leave a socket inode after exiting. Exercise that case
// even on the first fixture Boot; existence cannot witness the new actor.
fn seed_stale_control_socket(root: &Path) {
    let endpoint = root.join("control.sock");
    if !endpoint.exists() {
        drop(std::os::unix::net::UnixListener::bind(endpoint).unwrap());
    }
}
