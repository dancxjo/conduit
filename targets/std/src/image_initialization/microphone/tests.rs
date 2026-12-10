use super::*;
use conduit_host_make::{
    build_default_host_image, check_host_configuration, parse_host_configuration_conduit,
    BuildInputs,
};
use sha2::{Digest, Sha256};
use std::{fs, os::unix::fs::PermissionsExt};

#[test]
fn checked_microphone_boot_lists_reviewed_device_without_starting_capture() {
    let temp = tempfile::tempdir().unwrap();
    let provider = temp.path().join("arecord");
    let listing = temp.path().join("listed");
    let capture = temp.path().join("capture-opened");
    let limits = temp.path().join("provider-limit");
    let pattern = "\\001\\000".repeat(320);
    let script = format!(
        r#"#!/bin/sh
if [ "$1" = "--capture" ] && [ "$2" = "-l" ]; then
    printf 'listed' > '{}'
    printf '%s\n' 'card 65535: PeteFixture [Pete fixture], device 7: Fixture [Fixture]'
else
    printf 'opened' > '{}'
    while IFS= read -r line; do
        case "$line" in "Max address space"*) printf '%s\n' "$line" > '{}';; esac
    done < /proc/$$/limits
    while :; do printf '{}'; done
fi
"#,
        listing.display(),
        capture.display(),
        limits.display(),
        pattern,
    );
    fs::write(&provider, &script).unwrap();
    fs::set_permissions(&provider, fs::Permissions::from_mode(0o700)).unwrap();
    let digest = format!("{:x}", Sha256::digest(script.as_bytes()));
    let declaration = format!(
        r#"  base = {{kind: "audio/microphone", implementation: "std/alsa-plug-microphone-clip@1", initialization: {{executable: {:?}, executable_sha256: "{digest}", card_id: "PeteFixture", base_identity: "alsa-card-65535", device: 7, capture_milliseconds: 1000, timeout_milliseconds: 3000}}}}
  capability = {{kind: "media/capture-microphone-clip", pinned_implementation: "std/alsa-plug-microphone-clip@1"}}
  capability = {{kind: "media/listen-microphone-pcm", pinned_implementation: "{standing}"}}
  capability = {{kind: "media/capture-pcm-until-stop", pinned_implementation: "{stoppable}"}}
  need = {{id: "std/audio/alsa-input/alsa-card-65535/card-PeteFixture/device-7", class: "{MICROPHONE_CAPTURE_RESOURCE_CLASS}", slots: 1, bytes: 32000}}
"#,
        provider,
        standing = conduit_std_offers::MICROPHONE_PCM_IMPLEMENTATION,
        stoppable = conduit_std_offers::STOPPABLE_MICROPHONE_PCM_IMPLEMENTATION
    );
    let source = include_str!("../../../profiles/raspberry-pi-3-tick-workset.host.conduit")
            .replace("aarch64", "x86_64")
            .replace(r#"machine: "raspberry-pi-3-model-b-plus-rev-1.3", board: "raspberry-pi-3-model-b-plus-rev-1.3""#, r#"machine: "computer""#)
            .replace("raspberry-pi-os/serial@1", "hosted/serial@1")
            .replace("heap_arena_bytes: 67108864", "heap_arena_bytes: 268435456")
            .replace("  limits =", &format!("{declaration}  limits ="));
    let packages = conduit_workspace_make::package_set();
    let catalog = conduit_workspace_make::catalog();
    let checked = check_host_configuration(
        parse_host_configuration_conduit(&source).unwrap(),
        &catalog,
        &packages,
    )
    .unwrap();
    let image = build_default_host_image(
        checked.profile().clone(),
        &catalog,
        &packages,
        &BuildInputs {
            source_identity: "fixture/checked-microphone".into(),
            toolchain_available: true,
        },
    )
    .unwrap()
    .0;
    let config = StdHostConfig {
        host_id: "host/checked-microphone".into(),
        boot_id: "boot/checked-microphone".into(),
        offer_generation: OfferGeneration(1),
    };
    let mut host = StdHost::from_selected_timer_and_microphone_image(
        config.clone(),
        &image,
        &catalog,
        &checked,
    )
    .unwrap();
    assert!(listing.exists());
    assert!(!capture.exists());
    assert_eq!(host.microphone.as_ref().unwrap().observation().device, 7);
    assert_eq!(
        host.microphone_authority_grant("grant/fixture-microphone")
            .unwrap()
            .boot_id,
        config.boot_id
    );
    let standing = host
        .standing_microphone_authority_grant("grant/fixture-pcm")
        .unwrap();
    assert_eq!(
        standing.capability_id,
        conduit_std_offers::standing_microphone_pcm_offer().capability_id
    );
    let stoppable = host
        .stoppable_microphone_authority_grant("grant/fixture-pcm")
        .unwrap();
    assert_ne!(stoppable, standing);
    assert_eq!(
        stoppable.host_call_contract_id.as_str(),
        conduit_std_offers::START_MICROPHONE_PCM_OPERATION
    );
    check_funded_capture(&mut host, &capture, &limits);
    fs::remove_file(&capture).unwrap();
    check_funded_body_pcm(&mut host, &capture);
    fs::remove_file(&capture).unwrap();
    check_autonomous_staged_stop(&mut host, &capture);
    fs::remove_file(&capture).unwrap();
    fs::remove_file(listing).unwrap();
    fs::write(provider, format!("{script}\n# changed executable\n")).unwrap();
    assert!(
        StdHost::from_selected_timer_and_microphone_image(config, &image, &catalog, &checked)
            .err()
            .unwrap()
            .contains("SelectionDrift")
    );
    assert!(!temp.path().join("listed").exists());
    assert!(!capture.exists());
}
fn check_funded_capture(host: &mut StdHost, capture: &std::path::Path, limits: &std::path::Path) {
    use crate::hosted_microphone::{MicrophoneFailure, MicrophoneStreamStatus};
    use std::{sync::atomic::Ordering, time::Instant};
    let ledger = &host.kernel_resources;
    let memory = ledger.image_memory_observer();
    let baseline = memory.load(Ordering::Acquire);
    let blocker = ledger.fund_tick_preparation(128 * 1024 * 1024).unwrap();
    let adapter = host.microphone.as_mut().unwrap();
    assert!(matches!(
        adapter.reserve_standing_pcm(320, ledger),
        Err(MicrophoneFailure::InsufficientBacking),
    ));
    assert!(!capture.exists());
    drop(blocker);
    let prepared = adapter.reserve_standing_pcm(320, ledger).unwrap();
    let mut stream = adapter
        .begin_prepared_standing_pcm(1, prepared, || false)
        .unwrap();
    let charged = memory.load(Ordering::Acquire) - baseline;
    assert!(charged > 128 * 1024 * 1024);
    let deadline = Instant::now() + Duration::from_secs(3);
    for start in [0, 320] {
        loop {
            if let MicrophoneStreamStatus::Ready(header) = stream.poll(false).unwrap() {
                assert_eq!(header.start_frame(), start);
                assert_eq!(header.clock_id(), 1);
                assert!(stream.acknowledge(header));
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    let inherited = fs::read_to_string(limits).unwrap();
    let expected = ["134217728", "134217728"];
    assert_eq!(
        inherited
            .strip_prefix("Max address space")
            .unwrap()
            .split_whitespace()
            .take(2)
            .collect::<Vec<_>>(),
        expected
    );
    assert_eq!(stream.poll(true), Err(MicrophoneFailure::Cancelled));
    assert_eq!(memory.load(Ordering::Acquire), baseline);
    println!("reviewed standing capture returned {charged} bytes after cancellation");
}
fn prepare_pcm(host: &mut StdHost, autonomous: bool) -> crate::AdmittedRemoteFragment {
    use conduit_body::{
        Body, BodyPlan, BodyPlayIdentity, BodyPlotPlan, BodyWorkset, PreparedBodyFragment,
        ResidentPlot,
    };
    use conduit_planner::{
        default_expanded_placements, plan_expanded_authoring_with_options, ConnectionQueueLimits,
        ForeBoundaryKey, PlanningOptions,
    };
    use conduit_plot::{
        check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
        ProfileCatalog, StartupCatalog,
    };
    use std::collections::BTreeMap;

    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    conduit_semantic_catalog::install_text_pipeline_catalogs(&mut startup, &mut profiles).unwrap();
    conduit_semantic_catalog::install_microphone_clip_catalogs(&mut startup, &mut profiles)
        .unwrap();
    let source = if autonomous {
        r#"plot microphone-proof (
            >> stop: Empty
            audio: audio/pcm-frames@1...| >>
        ) {
            capture: media/capture-pcm-until-stop
            stop >> capture.stop
            capture.pcm >> audio
        }."#
    } else {
        r#"plot microphone-proof (
            >> request: Text
            audio: audio/pcm-frames@1...| >>
        ) {
            capture: media/listen-microphone-pcm
            request >> capture.request
            capture.pcm >> audio
        }"#
    };
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let expanded =
        expand_canonical_plot_for_authoring(&checked, "microphone-proof", &profiles).unwrap();
    let hosts = [host.advertisement().clone()];
    let placements = default_expanded_placements(&expanded.expanded, &hosts).unwrap();
    let track = ConnectionTrack::Payload;
    let boundaries = BTreeMap::from(
        [
            (
                PortDirection::Input,
                if autonomous { "stop" } else { "request" },
                if autonomous { 1 } else { 16 },
            ),
            (
                PortDirection::Output,
                "audio",
                conduit_std_offers::MICROPHONE_PCM_BLOCK_BYTES,
            ),
        ]
        .map(|(direction, port, byte_capacity)| {
            (
                ForeBoundaryKey {
                    direction,
                    front_port_id: port_id(port),
                    track,
                },
                ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity,
                },
            )
        }),
    );
    let plan = plan_expanded_authoring_with_options(
        &expanded,
        &hosts,
        &placements,
        &["conduit.base/local@1".into()],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 4096,
            authority_grants: &[if autonomous {
                host.stoppable_microphone_authority_grant("grant/fixture-stop")
            } else {
                host.standing_microphone_authority_grant("grant/fixture-standing")
            }
            .unwrap()],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundaries,
    )
    .unwrap();
    let plot = ResidentPlot::new(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
    );
    let body = Body::born_with_plots(
        BodyWorkset::from_plots([plot.clone()]).unwrap(),
        1,
        "capture/born".into(),
    )
    .unwrap();
    let wake = body.wake(1, "capture/wake".into()).unwrap().1;
    let body_plan = BodyPlan::seal(&wake, vec![BodyPlotPlan { plot, plan }]).unwrap();
    let body_play = BodyPlayIdentity::bind(&body_plan, 1);
    let scope =
        PreparedBodyFragment::prepare_for_host(&wake, &body_plan, &body_play, host.advertisement())
            .unwrap();
    host.prepare_funded_remote_fragment(scope).unwrap()
}

fn check_funded_body_pcm(host: &mut StdHost, capture: &std::path::Path) {
    use conduit_kernel::{scheduler::RemoteIngressOutcome, SignQuery};
    use std::{sync::atomic::Ordering, time::Instant};
    let track = ConnectionTrack::Payload;
    let memory = host.kernel_resources.image_memory_observer();
    let baseline = memory.load(Ordering::Acquire);
    let mut admitted = prepare_pcm(host, false);
    assert!(memory.load(Ordering::Acquire) - baseline > 128 * 1024 * 1024);
    assert!(!capture.exists());
    assert_eq!(
        admitted
            .runtime_mut()
            .admit_external_fore("request", track, 0, b"capture")
            .unwrap(),
        RemoteIngressOutcome::Accepted { sequence: 0 }
    );
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut frames = 0;
    let mut blocks = 0;
    let initial_capacity = admitted.runtime().kernel_signs().allocation_capacity();
    while blocks < 512 {
        admitted.step().unwrap();
        if let Some(request) = admitted.next_host_request() {
            assert!(host
                .complete_remote_microphone_host_call(&mut admitted, request, || false)
                .unwrap());
        }
        admitted.runtime_mut().poll_microphone_pcm(false).unwrap();
        if let Some(audio) = admitted
            .runtime_mut()
            .take_external_fore("audio", track)
            .unwrap()
        {
            let (header, _) = conduit_audio::PcmFrameHeader::decode_frame(&audio.bytes).unwrap();
            assert_eq!(header.sample_rate_hz(), 16_000);
            assert_eq!(header.start_frame(), frames);
            frames += u64::from(header.frame_count());
            blocks += 1;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    let signs = admitted.runtime().kernel_signs();
    assert_eq!(signs.allocation_capacity(), initial_capacity);
    let gap = signs
        .retention_gap()
        .expect("long PCM Play reports retired evidence");
    assert!(gap.entries >= 3 * (blocks - 2));
    println!(
        "settled PCM evidence retired with gap of {} Signs",
        gap.entries
    );
    host.release_remote_fragment(admitted).unwrap();
    assert_eq!(memory.load(Ordering::Acquire), baseline);
    assert!(host.kernel_resources.is_idle());
    println!("ordinary checked Body Play published {frames} funded microphone PCM frames");
}

fn check_autonomous_staged_stop(host: &mut StdHost, capture: &std::path::Path) {
    use conduit_kernel::scheduler::{RemoteIngressOutcome, SchedulerStatus};
    use std::time::Instant;

    let track = ConnectionTrack::Payload;
    let mut play = prepare_pcm(host, true);
    assert!(!capture.exists());
    play.step().unwrap();
    let start = play.next_host_request().unwrap();
    assert_eq!(start.input.admitted_bytes, 0);
    let deadline = Instant::now() + Duration::from_secs(5);
    let complete_next_block =
        |host: &mut StdHost, play: &mut crate::AdmittedRemoteFragment, request| {
            assert!(host
                .complete_remote_microphone_host_call(play, request, || false)
                .unwrap());
            while !play.runtime_mut().poll_microphone_pcm(false).unwrap() {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(2));
            }
        };
    complete_next_block(host, &mut play, start);
    play.step().unwrap();
    let next = play.next_host_request().unwrap();
    assert_ne!(next.call, start.call);
    // The first block stays on the one-item Fore Cord while the provider
    // stages the second. Stop must release capture without waiting for space.
    complete_next_block(host, &mut play, next);
    assert_eq!(
        play.runtime_mut()
            .admit_external_fore("stop", track, 0, &[])
            .unwrap(),
        RemoteIngressOutcome::Accepted { sequence: 0 }
    );
    play.step().unwrap();
    let finish = play.next_host_request().unwrap();
    assert_eq!(finish.call, next.call);
    assert!(host
        .complete_remote_microphone_host_call(&mut play, finish, || false)
        .unwrap());
    play.step().unwrap();
    assert!(play.next_host_request().is_none());
    assert!(play
        .runtime_mut()
        .take_external_fore("audio", track)
        .unwrap()
        .is_some());
    assert!(play
        .runtime_mut()
        .take_external_fore("audio", track)
        .unwrap()
        .is_none());
    assert_eq!(play.step().unwrap(), SchedulerStatus::Drained);
    host.release_remote_fragment(play).unwrap();
    assert!(host.kernel_resources.is_idle());
}
