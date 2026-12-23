mod delivery;
use super::*;
use conduit_core::{BootId, HostId, OfferGeneration, PlanFragment};
use conduit_std_host::StdHostConfig;

fn pending() -> (DurableHostRuntime, PlanFragment) {
    pending_from(1)
}

fn pending_from(first: u64) -> (DurableHostRuntime, PlanFragment) {
    let mut host = StdHost::new_with_config(StdHostConfig {
        host_id: HostId::from("worker-control-test"),
        boot_id: BootId::from("worker-control-boot"),
        offer_generation: OfferGeneration(1),
    });
    host.set_initial_kernel_play_sequence(first).unwrap();
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profile = conduit_plot::ProfileCatalog::new();
    conduit_semantic_catalog::install_text_pipeline_catalogs(&mut startup, &mut profile).unwrap();
    let syntax = conduit_plot::parse_syntax_document(
        "plot worker_control {\n \"greenhouse\" >> text/upper >> face/text(\"Result\")\n}\n",
    );
    let checked = conduit_plot::check_syntax_document(&syntax, &startup).unwrap();
    let expanded =
        conduit_plot::expand_canonical_plot(&checked, "worker_control", &profile).unwrap();
    let plan = host.plan_expanded_local(&expanded).unwrap();
    let fragment = plan.fragments[0].clone();
    let mut runtime = DurableHostRuntime::new("std/x86_64/computer".into(), "fixture".into(), host);
    admit_pending(&mut runtime, &fragment);
    (runtime, fragment)
}

fn admit_pending(runtime: &mut DurableHostRuntime, fragment: &PlanFragment) {
    assert!(runtime.remote_fragment.is_none() && runtime.pending_worker_text.is_none());
    let admitted = runtime.host.prepare_remote_fragment(fragment).unwrap();
    runtime.remote_fragment = Some(admitted);
    drive_remote_fragment(
        &mut runtime.host,
        runtime.remote_fragment.as_mut().unwrap(),
        &mut runtime.pending_worker_text,
        &mut Vec::new(),
        || false,
    )
    .unwrap();
    assert!(runtime.pending_worker_text.is_some());
}

fn result(runtime: &mut DurableHostRuntime) -> WorkerTextResult {
    let identity = runtime.remote_fragment.as_ref().unwrap().identity().clone();
    runtime
        .inspect_worker_text(&identity, runtime.host.advertisement().offer_generation.0)
        .unwrap()
        .unwrap()
}

#[test]
fn exact_acknowledgement_rejects_tampering_and_replay_without_duplicate_effect() {
    let (mut runtime, _) = pending();
    let expected = result(&mut runtime);
    let mut wire = serde_json::to_value(&expected).unwrap();
    wire["fragment"]["text"][0]["text"] = "forged".into();
    let forged = serde_json::from_value(wire).unwrap();
    let mut output = Vec::new();
    assert!(runtime
        .complete_worker_text_to(&forged, &mut output)
        .is_err());
    assert!(output.is_empty());
    assert_eq!(result(&mut runtime), expected);
    runtime
        .complete_worker_text_to(&expected, &mut output)
        .unwrap();
    let first = output.clone();
    assert!(String::from_utf8(first.clone())
        .unwrap()
        .contains("GREENHOUSE"));
    assert!(runtime
        .complete_worker_text_to(&expected, &mut output)
        .is_err());
    assert_eq!(output, first);
    runtime.release_remote().unwrap();
}

#[test]
fn write_failure_cancels_releases_and_forbids_retry() {
    struct Refuse;
    impl Write for Refuse {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("test refused"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let (mut runtime, fragment) = pending();
    let expected = result(&mut runtime);
    let error = runtime
        .complete_worker_text_to(&expected, &mut Refuse)
        .unwrap_err();
    assert!(error.starts_with("worker-text-effect-outcome-unknown:"));
    assert!(runtime.remote_fragment.is_none());
    assert!(runtime.pending_worker_text.is_none());
    assert!(runtime
        .complete_worker_text_to(&expected, &mut Vec::new())
        .is_err());
    let next = runtime.host.prepare_remote_fragment(&fragment).unwrap();
    runtime.host.release_remote_fragment(next).unwrap();
}

#[test]
fn inspection_requires_current_play_and_offer() {
    let (mut runtime, _) = pending();
    let mut identity = runtime.remote_fragment.as_ref().unwrap().identity().clone();
    let generation = runtime.host.advertisement().offer_generation.0;
    assert!(runtime
        .inspect_worker_text(&identity, generation + 1)
        .is_err());
    identity.boot_id = BootId::from("foreign");
    assert!(runtime.inspect_worker_text(&identity, generation).is_err());
    runtime.release_remote().unwrap();
}

fn marker(runtime: &mut DurableHostRuntime) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "worker-text-cancel-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    runtime.install_cancellation_signal(&root);
    root
}

#[test]
fn exact_cancellation_before_acknowledgement_prevents_effect_and_releases() {
    let (mut runtime, fragment) = pending();
    let expected = result(&mut runtime);
    let root = marker(&mut runtime);
    signal_remote_cancellation(
        &root,
        runtime
            .remote_fragment
            .as_ref()
            .unwrap()
            .identity()
            .active_play_id
            .as_str(),
    )
    .unwrap();
    let mut output = Vec::new();
    assert_eq!(
        runtime
            .complete_worker_text_to(&expected, &mut output)
            .unwrap_err(),
        "worker-text-cancelled"
    );
    assert!(output.is_empty());
    assert!(runtime.remote_fragment.is_none());
    assert!(runtime.pending_worker_text.is_none());
    let next = runtime.host.prepare_remote_fragment(&fragment).unwrap();
    runtime.host.release_remote_fragment(next).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn exact_cancellation_before_inspection_removes_pending_result() {
    let (mut runtime, _) = pending();
    let identity = runtime.remote_fragment.as_ref().unwrap().identity().clone();
    let generation = runtime.host.advertisement().offer_generation.0;
    let root = marker(&mut runtime);
    signal_remote_cancellation(&root, identity.active_play_id.as_str()).unwrap();
    assert_eq!(
        runtime
            .inspect_worker_text(&identity, generation)
            .unwrap_err(),
        "worker-text-cancelled"
    );
    assert!(runtime.remote_fragment.is_none());
    assert!(runtime.pending_worker_text.is_none());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn foreign_and_prefix_extended_cancellation_do_not_cancel_current_play() {
    let (mut runtime, _) = pending();
    let expected = result(&mut runtime);
    let root = marker(&mut runtime);
    signal_remote_cancellation(&root, "foreign-play").unwrap();
    assert_eq!(result(&mut runtime), expected);
    let extended = format!(
        "{}-foreign",
        runtime
            .remote_fragment
            .as_ref()
            .unwrap()
            .identity()
            .active_play_id
            .as_str()
    );
    signal_remote_cancellation(&root, &extended).unwrap();
    assert_eq!(result(&mut runtime), expected);
    runtime.release_remote().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn retired_worker_cannot_publish_or_release_the_last_reusable_play() {
    let (mut runtime, fragment) = pending_from(u64::MAX - 2);
    let root = marker(&mut runtime);
    let a = runtime.remote_fragment.as_ref().unwrap().identity().clone();
    let old = result(&mut runtime);
    use conduit_std_host::hosted_resource::ResourcePublicationRefusal as Refusal;
    let mut first = delivery::publish(&a, &old, 1);
    let stale = first.acquire(&delivery::reader()).unwrap();
    let old: WorkerTextResult = serde_json::from_slice(first.read(stale).unwrap()).unwrap();
    let request = runtime.pending_worker_text.unwrap();
    let mut output = Vec::new();
    signal_remote_cancellation(&root, a.active_play_id.as_str()).unwrap();
    assert_eq!(
        runtime
            .complete_worker_text_to(&old, &mut output)
            .unwrap_err(),
        "worker-text-cancelled"
    );
    assert!(output.is_empty());

    first.release(stale).unwrap();
    first.retire(&delivery::writer()).unwrap();
    assert_eq!(first.resident_bytes(), 0);
    drop(first);

    // Force the same placement, text and kernel-local request number.
    admit_pending(&mut runtime, &fragment);
    let b = runtime.remote_fragment.as_ref().unwrap().identity().clone();
    assert_eq!(a.host_id, b.host_id);
    assert_eq!(a.boot_id, b.boot_id);
    assert_eq!(a.plan_id, b.plan_id);
    assert_eq!(a.play_sequence, u64::MAX - 2);
    assert_eq!(b.play_sequence, u64::MAX - 1);
    assert_ne!(a.active_play_id, b.active_play_id);
    assert_eq!(runtime.pending_worker_text, Some(request));
    let current = result(&mut runtime);
    assert_eq!(old.fragment().text, current.fragment().text);
    assert_ne!(old, current);

    let mut second = delivery::publish(&b, &current, 2);
    let live = second.acquire(&delivery::reader()).unwrap();
    assert_eq!(second.read(stale), Err(Refusal::StaleLease));
    assert_eq!(second.release(stale), Err(Refusal::StaleLease));
    assert_eq!(
        second.retire(&delivery::writer()),
        Err(Refusal::ReadersPresent)
    );

    let token = [7u8; 32];
    let release = |identity| Request::ReleaseRemote {
        protocol: PROTOCOL,
        token: token.to_vec(),
        identity,
    };
    assert!(
        matches!(handle(release(a.clone()), &token, &mut runtime), Response::Refused { code, .. } if code == "remote-release-play-mismatch")
    );
    signal_remote_cancellation(&root, a.active_play_id.as_str()).unwrap();
    assert_eq!(
        runtime
            .complete_worker_text_to(&old, &mut output)
            .unwrap_err(),
        "worker-text-result-mismatch"
    );
    assert!(output.is_empty());
    assert_eq!(result(&mut runtime), current);
    let delivered: WorkerTextResult = serde_json::from_slice(second.read(live).unwrap()).unwrap();
    assert_eq!(delivered, current);
    runtime
        .complete_worker_text_to(&delivered, &mut output)
        .unwrap();
    assert_eq!(
        String::from_utf8(output)
            .unwrap()
            .matches("GREENHOUSE")
            .count(),
        1
    );
    assert!(matches!(
        handle(release(b), &token, &mut runtime),
        Response::RemoteReleased { .. }
    ));
    second.release(live).unwrap();
    second.retire(&delivery::writer()).unwrap();
    assert_eq!(second.resident_bytes(), 0);
    assert!(runtime.remote_fragment.is_none() && runtime.pending_worker_text.is_none());
    for _ in 0..2 {
        assert_eq!(
            runtime
                .host
                .prepare_remote_fragment(&fragment)
                .err()
                .unwrap(),
            "kernel Play sequence exhausted"
        );
    }
    fs::remove_dir_all(root).unwrap();
}
