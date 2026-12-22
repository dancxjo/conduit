//! Admitted remote fragment proof with a named finite fake ALSA provider.
use super::*;
use crate::{AdmittedRemoteFragment, StdHost, StdHostComposition, StdHostConfig};
use conduit_kernel::{scheduler::HostCallRequest, KernelEventKind};
use std::collections::BTreeMap;

#[path = "remote/standing.rs"]
mod standing;

enum CaptureMode {
    Clip,
    Windowed(u32, u32),
    Standing,
}

fn prepared(script: &str, request: &str) -> (PathBuf, StdHost, AdmittedRemoteFragment) {
    prepared_with_format(script, request, AlsaMicrophoneFormat::ExactHardware)
}

fn prepared_with_format(
    script: &str,
    request: &str,
    format: AlsaMicrophoneFormat,
) -> (PathBuf, StdHost, AdmittedRemoteFragment) {
    prepared_capture(script, request, format, false)
}

fn prepared_capture(
    script: &str,
    request: &str,
    format: AlsaMicrophoneFormat,
    pcm: bool,
) -> (PathBuf, StdHost, AdmittedRemoteFragment) {
    let mode = if pcm {
        CaptureMode::Windowed(41, 1)
    } else {
        CaptureMode::Clip
    };
    let (root, mut host, plan) = capture_plan(script, request, format, mode);
    let fragment = host.prepare_remote_fragment(&plan.fragments[0]).unwrap();
    (root, host, fragment)
}

fn capture_plan(
    script: &str,
    request: &str,
    format: AlsaMicrophoneFormat,
    mode: CaptureMode,
) -> (PathBuf, StdHost, conduit_core::Plan) {
    let pcm = !matches!(mode, CaptureMode::Clip);
    let pcm_millis = match mode {
        CaptureMode::Windowed(millis, _) => millis,
        _ => 0,
    };
    let (root, discovery) = parsed_fixture(script, "remote");
    let selected = discovery.observations[0].clone();
    let adapter = discovery
        .initialize_with_format(
            &selected,
            MicrophoneLimits {
                capture_milliseconds: 1,
                timeout: Duration::from_millis(u64::from(pcm_millis) + 2_000),
            },
            format,
        )
        .unwrap();
    let mut host = StdHost::new_with_microphone(
        StdHostConfig {
            host_id: HostId::from("host/remote-microphone-fixture"),
            boot_id: BootId::from("boot/remote-microphone-fixture"),
            offer_generation: OfferGeneration(1),
        },
        StdHostComposition::reference(),
        adapter,
    )
    .unwrap();
    if pcm {
        let executable = root.join("whisper-cli");
        let model = root.join("model.bin");
        fs::write(&executable, "#!/bin/sh\nexit 97\n").unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(&model, b"endpoint attachment fixture").unwrap();
        let discovery =
            crate::hosted_speech_recognition::WhisperDiscovery::inspect(&executable, &model)
                .unwrap();
        let coverage = crate::hosted_language::tests::fixture_coverage(
            &discovery.provider_identity(),
            "en",
            "language/english",
        );
        let recognizer = discovery
            .declare_language_coverage(coverage)
            .unwrap()
            .initialize(crate::hosted_speech_recognition::WhisperLimits {
                maximum_audio_bytes: conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32,
                maximum_text_bytes: conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES as u16,
                threads: 1,
                timeout: Duration::from_secs(2),
            })
            .unwrap();
        host.attach_whisper_clip_recognizer(recognizer).unwrap();
    }
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profiles = conduit_plot::ProfileCatalog::new();
    conduit_semantic_catalog::install_text_pipeline_catalogs(&mut startup, &mut profiles).unwrap();
    conduit_semantic_catalog::install_microphone_clip_catalogs(&mut startup, &mut profiles)
        .unwrap();
    let kind = match mode {
        CaptureMode::Windowed(..) => conduit_semantic_catalog::MICROPHONE_PCM_SOURCE_KIND,
        CaptureMode::Standing => conduit_semantic_catalog::MICROPHONE_STANDING_PCM_SOURCE_KIND,
        CaptureMode::Clip => conduit_semantic_catalog::MICROPHONE_CLIP_SOURCE_KIND,
    };
    let endpoint = if pcm {
        conduit_tongues::install_speech_recognition_adapters(&mut startup, &mut profiles).unwrap();
        " endpoint: speech/endpoint-windows\n microphone.pcm >> endpoint.frames\n"
    } else {
        ""
    };
    let configuration = match mode {
        CaptureMode::Windowed(millis, windows) => {
            format!("(capture-millis={millis}, capture-windows={windows})")
        }
        _ => String::new(),
    };
    let lifecycle = if matches!(mode, CaptureMode::Standing) {
        ""
    } else {
        "."
    };
    let source = format!("plot microphone-remote-fixture {{\n microphone: {kind}{configuration}\n \"{request}\" >> microphone.request\n{endpoint}}}{lifecycle}\n");
    let checked = conduit_plot::check_syntax_document(
        &conduit_plot::parse_syntax_document(&source),
        &startup,
    )
    .unwrap();
    let expanded =
        conduit_plot::expand_canonical_plot(&checked, "microphone-remote-fixture", &profiles)
            .unwrap();
    let advertisements = [host.advertisement().clone()];
    let placements =
        conduit_planner::default_expanded_placements(&expanded, &advertisements).unwrap();
    let grant_id = "grant/explicit-test-microphone";
    let grant = match mode {
        CaptureMode::Windowed(..) => host.microphone_pcm_authority_grant(grant_id),
        CaptureMode::Standing => host.standing_microphone_pcm_authority_grant(grant_id),
        CaptureMode::Clip => host.microphone_authority_grant(grant_id),
    }
    .unwrap();
    let pcm_limits = expanded
        .connections
        .iter()
        .filter(|connection| connection.source_port_id.as_str() == "pcm")
        .map(|connection| {
            (
                (
                    connection.source_gear_id.clone(),
                    connection.source_port_id.clone(),
                    connection.sink_gear_id.clone(),
                    connection.sink_port_id.clone(),
                ),
                conduit_planner::ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: conduit_std_offers::MICROPHONE_PCM_BLOCK_BYTES,
                },
            )
        })
        .collect();
    let plan = conduit_planner::plan_expanded_canonical_with_connection_limits(
        &expanded,
        &advertisements,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        conduit_planner::PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 256,
            authority_grants: &[grant],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &pcm_limits,
    )
    .unwrap();
    (root, host, plan)
}

fn microphone_request(host: &mut StdHost, remote: &mut AdmittedRemoteFragment) -> HostCallRequest {
    for _ in 0..64 {
        if let Some(request) = remote.next_host_request() {
            if remote
                .host_request_view(request)
                .unwrap()
                .contract_id
                .as_str()
                == conduit_std_offers::MICROPHONE_CLIP_OPERATION
            {
                return request;
            }
            assert!(!host
                .complete_remote_microphone_host_call(remote, request, || false)
                .unwrap());
            assert!(remote.complete_portable_host_call(request).unwrap());
        } else {
            remote.step().unwrap();
        }
    }
    panic!("admitted fake-provider fragment never requested microphone capture")
}

#[test]
fn admitted_remote_microphone_uses_selected_provider_and_retains_bounded_capture() {
    let _process = microphone_process();
    for format in [
        AlsaMicrophoneFormat::ExactHardware,
        AlsaMicrophoneFormat::AlsaPlug,
    ] {
        let (root, mut host, mut remote) = prepared_with_format(
            "#!/bin/sh\ndd if=/dev/zero bs=32 count=1 2>/dev/null\n",
            "capture",
            format,
        );
        let request = microphone_request(&mut host, &mut remote);
        assert!(host
            .complete_remote_microphone_host_call(&mut remote, request, || false)
            .unwrap());
        let receipt = host.microphone.as_mut().unwrap().take_receipt().unwrap();
        assert_eq!(receipt.raw_pcm_bytes, 32);
        assert_eq!(receipt.card_id, "DSP");
        assert_eq!(receipt.device, 7);
        assert_eq!(receipt.implementation_id, format.implementation_id());
        host.release_remote_fragment(remote).unwrap();
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn remote_microphone_invalid_request_and_missing_provider_do_not_capture() {
    let _process = microphone_process();
    for (input, missing, expected) in [
        ("not-capture", false, "not exact"),
        ("capture", true, "no initialized adapter"),
    ] {
        let (root, mut host, mut remote) = prepared("#!/bin/sh\nexit 7\n", input);
        let request = microphone_request(&mut host, &mut remote);
        let selected = if missing {
            host.microphone.take()
        } else {
            None
        };
        let error = host
            .complete_remote_microphone_host_call(&mut remote, request, || false)
            .unwrap_err();
        assert!(error.contains(expected), "{error}");
        if let Some(adapter) = selected {
            host.microphone = Some(adapter);
        }
        assert!(host.microphone.as_mut().unwrap().take_receipt().is_none());
        host.release_remote_fragment(remote).unwrap();
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn remote_microphone_provider_failure_and_cancellation_complete_without_audio() {
    let _process = microphone_process();
    for cancelled in [false, true] {
        let (root, mut host, mut remote) = prepared("#!/bin/sh\nprintf '\\000\\000'\n", "capture");
        let request = microphone_request(&mut host, &mut remote);
        assert!(host
            .complete_remote_microphone_host_call(&mut remote, request, || cancelled)
            .unwrap());
        assert!(host.microphone.as_mut().unwrap().take_receipt().is_none());
        host.release_remote_fragment(remote).unwrap();
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn remote_microphone_rejects_foreign_host_boot_and_generation_before_capture() {
    let _process = microphone_process();
    for change in ["host", "boot", "generation"] {
        let (root, mut host, mut remote) = prepared("#!/bin/sh\nexit 7\n", "capture");
        let request = microphone_request(&mut host, &mut remote);
        let original = host.advertisement.clone();
        match change {
            "host" => host.advertisement.host_id = HostId::from("host/different"),
            "boot" => host.advertisement.boot_id = BootId::from("boot/different"),
            _ => host.advertisement.offer_generation.0 += 1,
        }
        assert!(host
            .complete_remote_microphone_host_call(&mut remote, request, || false)
            .unwrap_err()
            .contains("another Host, Boot, or offer generation"));
        assert!(host.microphone.as_mut().unwrap().take_receipt().is_none());
        host.advertisement = original;
        host.release_remote_fragment(remote).unwrap();
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn changed_microphone_format_is_refused_before_provider_execution() {
    let _process = microphone_process();
    let (root, mut host, mut remote) = prepared("#!/bin/sh\nexit 97\n", "capture");
    let (other_root, mut other, other_remote) = prepared_with_format(
        "#!/bin/sh\nexit 98\n",
        "capture",
        AlsaMicrophoneFormat::AlsaPlug,
    );
    let request = microphone_request(&mut host, &mut remote);
    let original = host.microphone.take();
    host.microphone = other.microphone.take();
    assert!(host
        .complete_remote_microphone_host_call(&mut remote, request, || false)
        .unwrap_err()
        .contains("exact planned Back"));
    assert!(host.microphone.as_mut().unwrap().take_receipt().is_none());
    other.microphone = host.microphone.take();
    host.microphone = original;
    host.release_remote_fragment(remote).unwrap();
    other.release_remote_fragment(other_remote).unwrap();
    fs::remove_dir_all(root).unwrap();
    fs::remove_dir_all(other_root).unwrap();
}

#[test]
fn remote_microphone_capture_can_be_polled_between_fragment_steps() {
    let _process = microphone_process();
    let (root, mut host, mut remote) = prepared_with_format(
        "#!/bin/sh\ndd if=/dev/zero bs=32 count=1 2>/dev/null\n",
        "capture",
        AlsaMicrophoneFormat::AlsaPlug,
    );
    let request = microphone_request(&mut host, &mut remote);
    assert!(host
        .begin_remote_microphone_host_call(&mut remote, request, || false)
        .unwrap());
    assert!(host
        .begin_remote_microphone_host_call(&mut remote, request, || false)
        .unwrap_err()
        .contains("in-flight microphone capture"));
    remote.step().unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !host
        .poll_remote_microphone_host_call(&mut remote, || false)
        .unwrap()
    {
        assert!(std::time::Instant::now() < deadline);
        remote.step().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let receipt = host.microphone.as_mut().unwrap().take_receipt().unwrap();
    assert_eq!(receipt.raw_pcm_bytes, 32);
    assert!(!host
        .poll_remote_microphone_host_call(&mut remote, || false)
        .unwrap());
    host.release_remote_fragment(remote).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn remote_microphone_can_cancel_after_begin_without_delivering_audio() {
    let _process = microphone_process();
    let (root, mut host, mut remote) = prepared("#!/bin/sh\nsleep 1\n", "capture");
    let request = microphone_request(&mut host, &mut remote);
    assert!(host
        .begin_remote_microphone_host_call(&mut remote, request, || false)
        .unwrap());
    assert!(host
        .poll_remote_microphone_host_call(&mut remote, || true)
        .unwrap());
    assert!(host.microphone.as_mut().unwrap().take_receipt().is_none());
    assert!(!host
        .poll_remote_microphone_host_call(&mut remote, || false)
        .unwrap());
    host.release_remote_fragment(remote).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn selected_microphone_pcm_fragment_completes_three_blocks_and_closes() {
    let _process = microphone_process();
    let (root, mut host, mut remote) = prepared_capture(
        "#!/bin/sh\ndd if=/dev/zero bs=1312 count=1 2>/dev/null\n",
        "capture",
        AlsaMicrophoneFormat::AlsaPlug,
        true,
    );
    let mut calls = 0;
    let mut source = None;
    let mut complete = false;
    for _ in 0..96 {
        if let Some(request) = remote.next_host_request() {
            let work = remote.host_request_view(request).unwrap();
            if work.contract_id.as_str() == conduit_std_offers::MICROPHONE_PCM_OPERATION {
                source = Some(request.node);
                assert_eq!(request.request.0, calls);
                assert_eq!(work.input, if calls == 0 { &b"capture"[..] } else { &[0] });
                assert!(host
                    .complete_remote_microphone_host_call(&mut remote, request, || false)
                    .unwrap());
                calls += 1;
            } else {
                assert!(remote.complete_portable_host_call(request).unwrap());
            }
        } else if remote.step().unwrap() == conduit_kernel::scheduler::SchedulerStatus::Drained {
            complete = true;
            break;
        }
    }
    assert!(complete);
    assert_eq!(calls, 4);
    let source = source.unwrap();
    let signs = remote.runtime().kernel_signs();
    assert!(!signs
        .events()
        .any(|event| event.kind == KernelEventKind::BackFailed));
    assert_eq!(
        signs
            .events()
            .filter(|event| event.node != source && event.kind == KernelEventKind::ValueConsumed)
            .count(),
        3
    );
    assert!(signs
        .events()
        .any(|event| { event.node == source && event.kind == KernelEventKind::BackCompleted }));
    host.release_remote_fragment(remote).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn resident_body_pulls_selected_microphone_pcm_into_speech_endpoint() {
    std::thread::Builder::new()
        .stack_size(4 * 1024 * 1024)
        .spawn(|| {
            use conduit_body::{Body, BodyPlan, BodyPlotPlan, ResidentPlot};
            let _process = microphone_process();
            const DURATION: u32 = 12_001;
            const WINDOWS: usize = 2;
            const BLOCKS: usize = DURATION.div_ceil(20) as usize * WINDOWS;
            const CALLS: usize = BLOCKS + WINDOWS;
            let (root, mut host, plan) = capture_plan(
                r#"#!/bin/sh
while [ "$1" != --samples ]; do
    [ "$#" -gt 0 ] || exit 1
    shift
done
[ "$2" = 192016 ] || exit 2
printf 'capture window\n' >> "$(dirname "$0")/windows.log"
dd if=/dev/zero bs=384032 count=1 2>/dev/null
"#,
                "capture",
                AlsaMicrophoneFormat::AlsaPlug,
                CaptureMode::Windowed(DURATION, WINDOWS as u32),
            );
            let source = plan.source_document_id.clone();
            let checked = plan.checked_plot_id.clone();
            let body = Body::born(
                source.clone(),
                checked.clone(),
                1,
                "sign/mic-pcm-born".into(),
            )
            .unwrap();
            let (_, wake) = body.wake(2, "sign/mic-pcm-woke".into()).unwrap();
            let plan = BodyPlan::seal(
                &wake,
                vec![BodyPlotPlan {
                    plot: ResidentPlot::new(source, checked),
                    plan,
                }],
            )
            .unwrap();
            let report = host
                .run_body_plan_to(
                    crate::body_execution::BodyRunRequest {
                        wake: &wake,
                        plan: &plan,
                        control: &crate::RunControl::default(),
                        keyboard: None,
                    },
                    &mut std::io::sink(),
                    &mut crate::ThreadTimer,
                )
                .unwrap();
            assert_eq!(
                report.terminal,
                conduit_core::TerminalDisposition::Completed,
                "{:?}",
                report.failure
            );
            let last_request = report
                .kernel_events
                .iter()
                .find(|event| {
                    event.kind == KernelEventKind::HostCallCompleted
                        && event.request == Some(conduit_kernel::RequestId((CALLS - 1) as u32))
                })
                .expect("final capture acknowledgement");
            assert_eq!(
                report
                    .kernel_events
                    .iter()
                    .filter(|event| {
                        event.kind == KernelEventKind::HostCallCompleted
                            && event.node == last_request.node
                    })
                    .count(),
                CALLS
            );
            assert_eq!(
                report
                    .kernel_events
                    .iter()
                    .filter(|event| {
                        event.kind == KernelEventKind::ValueConsumed
                            && event.node != last_request.node
                    })
                    .count(),
                BLOCKS
            );
            assert!(!report
                .kernel_events
                .iter()
                .any(|event| event.kind == KernelEventKind::BackFailed));
            assert_eq!(
                fs::read_to_string(root.join("windows.log"))
                    .unwrap()
                    .lines()
                    .count(),
                WINDOWS
            );
            fs::remove_dir_all(root).unwrap();
        })
        .unwrap()
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
}
