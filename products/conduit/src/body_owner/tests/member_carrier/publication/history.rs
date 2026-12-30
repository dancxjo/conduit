//! Same Body and retained Recorder generation through the ordinary History Source.
//! The workset approval is explicitly supplied by the trusted test fixture.
use super::*;
use crate::durable_host::owner::controller::continuing::RunWorker;
use conduit_body::{BodyId, BodyState};
use conduit_face::{Face, PreparedQuantitySeries};
use conduitos::native_face_scene::NativeFaceScene;
use std::time::{Duration, Instant};

const HISTORY_SOURCE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../plots/environment-recording-history/main.conduit"
));

pub(super) fn prove_retained_face(
    root: &Path,
    body: &BodyId,
    reference: &BoundedResourceRef,
    producer: RecordingContext<'_>,
    payload: &[u8],
    current: StdHostConfig,
    live_service: Option<&Path>,
) {
    let (host, captured) =
        crate::durable_host::selected_host_configuration::reopen_committed_recording(
            &root.join("snapshots"),
            reference,
            RecordingContext { ..producer },
            current.clone(),
        );
    assert_eq!(captured, payload);
    let retained = state::load(root).unwrap().unwrap();
    assert_eq!(&retained.body_id, body);
    let mut owner = Owner::resume(host, retained).unwrap();
    owner.restore_execution(root).unwrap();
    owner.persist(root).unwrap();

    owner
        .prepare_installed_member_carrier_receiver(root)
        .unwrap();
    owner
        .verify_committed_recording_for_history(
            root,
            reference,
            RecordingContext { ..producer },
            &captured,
        )
        .unwrap();
    let foreign_plan = PlanId::from("plan/foreign-recording");
    assert!(owner
        .verify_committed_recording_for_history(
            root,
            reference,
            RecordingContext {
                plan: &foreign_plan,
                ..producer
            },
            &captured,
        )
        .is_err());
    let mut changed_payload = captured;
    changed_payload[0] ^= 1;
    assert!(owner
        .verify_committed_recording_for_history(
            root,
            reference,
            RecordingContext { ..producer },
            &changed_payload,
        )
        .is_err());

    let source = crate::plot_source::parse(HISTORY_SOURCE).unwrap();
    let plot = source
        .expand_named_for_authoring("environment-recording-history")
        .unwrap();
    let expected = owner.session.evidence().clone();
    owner
        .commit_admitted_workset_revision(root, &expected, &[(&source, &plot)])
        .unwrap();
    let browser =
        crate::durable_host::owner::controller::participants::BrowserHistoryProof::prepare_local(
            &mut owner,
            root,
            live_service.map(|service| service.join("native-abi")),
        );
    let (face, mut worker) = start_history(&mut owner, root, &current);
    assert_eq!(face.basis.body_id.as_ref(), Some(body));
    for (channel, value) in [
        ("channel/t", Quantity::new(20, Unit::Celsius)),
        ("channel/h", Quantity::new(50, Unit::Percent)),
    ] {
        let series = PreparedQuantitySeries::prepare(&face, channel, 64).unwrap();
        assert_eq!(
            series.producer(),
            [
                producer.host.as_str(),
                producer.boot.as_str(),
                producer.plan.as_str(),
                producer.play.as_str(),
            ]
        );
        let [sample] = series.samples() else {
            panic!("one original committed sample expected");
        };
        assert_eq!(
            (sample.sequence, sample.boot_ms),
            (1, recovery::CAPTURED_AT_BOOT_MS)
        );
        assert_eq!(sample.value, Some(value));
    }
    verify_native_scene(&face, "Relative humidity");

    browser.verify_same_face(&mut owner, root, &face);
    finish_history(&mut owner, root, &mut worker);
    assert_eq!(&state::load(root).unwrap().unwrap().body_id, body);
    if let Some(service) = live_service {
        serve_browser(root, service, owner, body, &current, 2);
    }
}

fn serve_browser(
    root: &Path,
    service: &Path,
    owner: Owner,
    body: &BodyId,
    current: &StdHostConfig,
    channels: usize,
) {
    use crate::durable_host_control::environment_history_fixture::{
        serve_owner, FixtureIdentity, FixtureStop,
    };
    let binary = std::path::PathBuf::from(
        std::env::var_os("CONDUIT_RECORDING_PROOF_BIN").expect("current product CLI"),
    );
    assert!(binary.is_absolute() && binary.is_file());
    let ready = serde_json::json!({
        "schema": "conduit.proof/environment-recording-owner-service@1",
        "state_dir": root, "binary": binary, "body_id": body,
        "owner_host_id": current.host_id, "owner_boot_id": current.boot_id,
        "fixture": "authenticated-committed-recording",
        "samples_per_channel": (channels == 2).then_some(1),
        "first_samples_per_channel": (channels == 4).then_some(1),
        "second_samples_per_channel": (channels == 4).then_some(2),
        "channels": channels,
    });
    std::fs::write(
        service.join("ready.json"),
        serde_json::to_vec(&ready).unwrap(),
    )
    .unwrap();
    let served = serve_owner(
        root,
        owner,
        None,
        FixtureIdentity {
            target_id: "test/committed-recording-owner".into(),
            image_content_digest: "test/committed-recording-history".into(),
        },
        Duration::from_secs(120),
        Duration::from_secs(15),
        || Ok(service.join("stop").is_file()),
    )
    .unwrap();
    assert_eq!(served.stop, FixtureStop::Requested);
    assert_eq!(&served.owner.session.evidence().body_id, body);
    assert!(served.owner.current_play_id().is_none());
    assert_eq!(
        served.owner.session.evidence().body.state,
        BodyState::Lulled
    );
    std::fs::write(service.join("retired"), "ordinary Lull completed").unwrap();
}

fn start_history(owner: &mut Owner, root: &Path, current: &StdHostConfig) -> (Face, RunWorker) {
    let mut worker = owner.start_service_run(root, 30_000, false, 0).unwrap();
    let until = Instant::now() + Duration::from_secs(15);
    let face = loop {
        assert!(!worker.progress(owner, root).unwrap());
        if let Some(contribution) = owner.runtime_faces.first() {
            assert!(owner.runtime_face_scope_matches_current(contribution));
            assert_eq!(contribution.scope().boot(), &current.boot_id);
            break owner.local_face_snapshot().unwrap();
        }
        assert!(
            Instant::now() < until,
            "committed History Source emitted no Face"
        );
        std::thread::sleep(Duration::from_millis(5));
    };

    (face, worker)
}

fn verify_native_scene(face: &Face, humidity_label: &str) {
    let mut scene = NativeFaceScene::prepare(face.clone(), 640, 480).unwrap();
    let mut displayed = String::new();
    for _ in 0..scene.pages() {
        let frame = scene.frame().unwrap();
        assert_eq!(frame.face_id, &face.identity);
        for command in frame.scene.commands() {
            displayed.push_str(command.payload());
        }
        scene.turn_page(true);
    }
    assert!(displayed.contains("Temperature"));
    assert!(displayed.contains(humidity_label), "{displayed}");
}

fn finish_history(owner: &mut Owner, root: &Path, worker: &mut RunWorker) {
    worker.request_lull().unwrap();
    let until = Instant::now() + Duration::from_secs(15);
    while !worker.progress(owner, root).unwrap() {
        assert!(Instant::now() < until, "History Source failed to retire");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(owner.session.evidence().body.state, BodyState::Lulled);
}

pub(super) fn prove_paired_retained_face(
    root: &Path,
    body: &BodyId,
    originals: [(&BoundedResourceRef, RecordingContext<'_>, &[u8]); 2],
    current: StdHostConfig,
    live_service: Option<&Path>,
) {
    let (host, captured) =
        crate::durable_host::selected_host_configuration::reopen_committed_recording_pair(
            &root.join("snapshots"),
            originals
                .each_ref()
                .map(|(reference, producer, _)| (*reference, RecordingContext { ..*producer })),
            current.clone(),
        );
    let retained = state::load(root).unwrap().unwrap();
    assert_eq!(&retained.body_id, body);
    let mut owner = Owner::resume(host, retained).unwrap();
    owner.restore_execution(root).unwrap();
    owner.persist(root).unwrap();
    owner
        .prepare_installed_member_carrier_receiver(root)
        .unwrap();
    for ((reference, producer, expected), bytes) in originals.iter().zip(&captured) {
        assert_eq!(bytes, expected);
        owner
            .verify_committed_recording_for_history(
                root,
                reference,
                RecordingContext { ..*producer },
                bytes,
            )
            .unwrap();
    }
    let source = crate::plot_source::parse(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../plots/environment-recording-pair-history/main.conduit"
    )))
    .unwrap();
    let plot = source
        .expand_named_for_authoring("environment-recording-pair-history")
        .unwrap();
    let expected = owner.session.evidence().clone();
    owner
        .commit_admitted_workset_revision(root, &expected, &[(&source, &plot)])
        .unwrap();
    let browser =
        crate::durable_host::owner::controller::participants::BrowserHistoryProof::prepare_local(
            &mut owner,
            root,
            live_service.map(|service| service.join("native-abi")),
        );
    let (face, mut worker) = start_history(&mut owner, root, &current);
    assert_eq!(face.basis.body_id.as_ref(), Some(body));
    for (index, slot) in ["first", "second"].into_iter().enumerate() {
        let producer = &originals[index].1;
        for (suffix, quantity) in [
            ("t", Quantity::new(20, Unit::Celsius)),
            ("h", Quantity::new(50, Unit::Percent)),
        ] {
            let channel = format!("{slot}/channel/{suffix}");
            let series = PreparedQuantitySeries::prepare(&face, &channel, 64).unwrap();
            assert_eq!(
                series.producer(),
                [
                    producer.host.as_str(),
                    producer.boot.as_str(),
                    producer.plan.as_str(),
                    producer.play.as_str()
                ]
            );
            if index == 0 {
                let [sample] = series.samples() else {
                    panic!("one original committed sample expected for {channel}");
                };
                assert_eq!(
                    (sample.sequence, sample.boot_ms),
                    (1, recovery::CAPTURED_AT_BOOT_MS)
                );
                assert_eq!(sample.value, Some(quantity));
            } else {
                let [first, last] = series.samples() else {
                    panic!("two original committed samples expected for {channel}");
                };
                assert_eq!(
                    (first.sequence, first.boot_ms, first.gap_before),
                    (1, 901, None)
                );
                assert_eq!(
                    (last.sequence, last.boot_ms, last.gap_before),
                    (3, 1100, Some((2, 2)))
                );
                for sample in [first, last] {
                    assert_eq!(sample.value, None);
                    assert_eq!(sample.unavailable_reason, Some("capture-timeout"));
                }
            }
        }
    }
    verify_native_scene(&face, "Humidity");
    browser.verify_paired_face(&mut owner, root, &face);
    finish_history(&mut owner, root, &mut worker);
    if let Some(service) = live_service {
        serve_browser(root, service, owner, body, &current, 4);
    }
}
