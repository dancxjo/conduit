use super::*;
use conduit_core::{BaseImplementationId, BootId, HostId, OfferGeneration};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Mutex, MutexGuard,
};

static MICROPHONE_PROCESS: Mutex<()> = Mutex::new(());

fn microphone_process() -> MutexGuard<'static, ()> {
    MICROPHONE_PROCESS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn fixture(script: &str, suffix: &str) -> (PathBuf, PathBuf) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "conduit-alsa-microphone-{}-{suffix}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir(&root).unwrap();
    let executable = root.join("arecord");
    fs::write(&executable, script).unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
    (root, executable)
}

fn listing() -> &'static str {
    "**** List of CAPTURE Hardware Devices ****\ncard 1: DSP [SOF DSP], device 7: DMIC16kHz [DMIC16kHz]\n"
}

fn parsed_fixture(script: &str, suffix: &str) -> (PathBuf, AlsaMicrophoneDiscovery) {
    let (root, executable) = fixture(script, suffix);
    let executable = executable.canonicalize().unwrap();
    let discovery = AlsaMicrophoneDiscovery {
        executable_sha256: digest_file(&executable).unwrap(),
        executable,
        observations: parse_arecord_list(listing(), Path::new("/missing")).unwrap(),
    };
    (root, discovery)
}

#[test]
fn parses_exact_capture_rows_and_empty_inventory() {
    let rows = parse_arecord_list(listing(), Path::new("/missing")).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].card_id, "DSP");
    assert_eq!(rows[0].device, 7);
    assert_eq!(rows[0].base_identity, "alsa-card-1");
    assert!(parse_arecord_list("no devices\n", Path::new("/missing"))
        .unwrap()
        .is_empty());
}

#[test]
fn malformed_rows_and_invalid_limits_fail_closed() {
    assert_eq!(
        parse_arecord_list("card malformed\n", Path::new("/missing")),
        Err(MicrophoneFailure::InvalidDiscovery)
    );
    assert_eq!(
        validate_limits(MicrophoneLimits {
            capture_milliseconds: 0,
            timeout: Duration::from_secs(1),
        }),
        Err(MicrophoneFailure::InvalidLimits)
    );
    // This assertion is about the empty-inventory selection boundary. Other
    // tests exercise the real provider process; keep this branch independent
    // of process-slot pressure in the parallel host unit lane.
    let (root, executable) = fixture("#!/bin/sh\nexit 0\n", "no-endpoint");
    let executable = executable.canonicalize().unwrap();
    let discovery = AlsaMicrophoneDiscovery {
        executable_sha256: digest_file(&executable).unwrap(),
        executable,
        observations: parse_arecord_list("", Path::new("/missing")).unwrap(),
    };
    let absent = AlsaMicrophoneObservation {
        card_index: 0,
        card_id: "absent".into(),
        card_name: "absent".into(),
        device: 0,
        device_name: "absent".into(),
        base_identity: "absent".into(),
    };
    assert!(matches!(
        discovery.initialize(
            &absent,
            MicrophoneLimits {
                capture_milliseconds: 1,
                timeout: Duration::from_secs(1),
            }
        ),
        Err(MicrophoneFailure::NoEndpoint)
    ));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn exact_discovery_selection_and_bounded_capture_produce_a_receipt() {
    let _process = microphone_process();
    let script = format!(
        "#!/bin/sh\nif [ \"$2\" = -l ]; then printf '{}'; exit 0; fi\ndd if=/dev/zero bs=32 count=1 2>/dev/null\nprintf diagnostic >&2\n",
        listing().replace('\n', "\\n")
    );
    let (root, executable) = fixture(&script, "success");
    let discovery = AlsaMicrophoneDiscovery::inspect(&executable).unwrap();
    assert_eq!(discovery.observations.len(), 1);
    let selected = discovery.observations[0].clone();
    let mut adapter = discovery
        .initialize(
            &selected,
            MicrophoneLimits {
                capture_milliseconds: 1,
                timeout: Duration::from_secs(2),
            },
        )
        .unwrap();
    let raw = adapter.capture(|| false).unwrap();
    assert_eq!(raw, [0; 32]);
    let receipt = adapter.take_receipt().unwrap();
    assert_eq!(receipt.raw_pcm_bytes, 32);
    assert_eq!(receipt.diagnostic_bytes, 10);
    assert_eq!(receipt.card_id, "DSP");
    assert_eq!(receipt.device, 7);
    assert_eq!(receipt.sample_rate_hz, 16_000);
    assert!(!receipt.executable_sha256.is_empty());
    assert!(!receipt.raw_pcm_sha256.is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn stale_selection_and_oversized_capture_are_distinct() {
    let (root, discovery) = parsed_fixture("#!/bin/sh\nexit 0\n", "overflow");
    let mut stale = discovery.observations[0].clone();
    stale.device = 8;
    assert!(matches!(
        discovery.clone().initialize(
            &stale,
            MicrophoneLimits {
                capture_milliseconds: 1_000,
                timeout: Duration::from_secs(2),
            }
        ),
        Err(MicrophoneFailure::SelectionDrift)
    ));
    let selected = discovery.observations[0].clone();
    let mut adapter = discovery
        .initialize(
            &selected,
            MicrophoneLimits {
                capture_milliseconds: 6_000,
                timeout: Duration::from_secs(2),
            },
        )
        .unwrap();
    assert_eq!(
        adapter.finish_capture(
            true,
            BoundedRead {
                bytes: vec![0; MAXIMUM_RAW_PCM_BYTES],
                overflowed: true,
            },
            BoundedRead {
                bytes: vec![],
                overflowed: false,
            },
            raw_bytes_for_duration(6_000),
        ),
        Err(MicrophoneFailure::OutputOverflow)
    );
    assert!(adapter.take_receipt().is_none());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn discovery_overflow_fails_closed() {
    let _process = microphone_process();
    let oversized = format!(
        "#!/bin/sh\nif [ \"$2\" = -l ]; then dd if=/dev/zero bs={} count=1 2>/dev/null; exit 0; fi\n",
        MAXIMUM_DISCOVERY_BYTES + 1
    );
    let (overflow_root, overflow_executable) = fixture(&oversized, "discovery-overflow");
    assert!(matches!(
        AlsaMicrophoneDiscovery::inspect(&overflow_executable),
        Err(MicrophoneFailure::DiscoveryFailed)
    ));
    fs::remove_dir_all(overflow_root).unwrap();
}

#[test]
fn short_capture_fails_closed() {
    let short = "#!/bin/sh\nprintf '\\000\\000'\n";
    let (short_root, discovery) = parsed_fixture(short, "short-capture");
    let selected = discovery.observations[0].clone();
    let mut adapter = discovery
        .initialize(
            &selected,
            MicrophoneLimits {
                capture_milliseconds: 1,
                timeout: Duration::from_secs(2),
            },
        )
        .unwrap();
    assert_eq!(
        adapter.finish_capture(
            true,
            BoundedRead {
                bytes: vec![0; 2],
                overflowed: false,
            },
            BoundedRead {
                bytes: vec![],
                overflowed: false,
            },
            raw_bytes_for_duration(1),
        ),
        Err(MicrophoneFailure::ShortCapture)
    );
    assert!(adapter.take_receipt().is_none());
    fs::remove_dir_all(short_root).unwrap();
}

#[test]
fn cancellation_kills_and_reaps_the_provider() {
    let _process = microphone_process();
    let script = format!(
        "#!/bin/sh\nif [ \"$2\" = -l ]; then printf '{}'; exit 0; fi\ntouch \"$0.started\"\nwhile :; do :; done\n",
        listing().replace('\n', "\\n")
    );
    let (root, executable) = fixture(&script, "cancel");
    let discovery = AlsaMicrophoneDiscovery::inspect(&executable).unwrap();
    let selected = discovery.observations[0].clone();
    let mut adapter = discovery
        .initialize(
            &selected,
            MicrophoneLimits {
                capture_milliseconds: 1_000,
                timeout: Duration::from_secs(2),
            },
        )
        .unwrap();
    assert_eq!(
        adapter.capture(|| root.join("arecord.started").exists()),
        Err(MicrophoneFailure::Cancelled)
    );
    assert!(adapter.take_receipt().is_none());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn authorized_microphone_clip_runs_through_whisper_in_one_plan_play() {
    let _process = microphone_process();
    let microphone_script = format!(
        "#!/bin/sh\nif [ \"$2\" = -l ]; then printf '{}'; exit 0; fi\nprintf '\\001'; dd if=/dev/zero bs=319 count=1 2>/dev/null\n",
        listing().replace('\n', "\\n")
    );
    let (microphone_root, microphone_executable) = fixture(&microphone_script, "plan-microphone");
    let discovery = AlsaMicrophoneDiscovery::inspect(&microphone_executable).unwrap();
    let selected = discovery.observations[0].clone();
    let microphone = discovery
        .initialize(
            &selected,
            MicrophoneLimits {
                capture_milliseconds: 10,
                timeout: Duration::from_secs(2),
            },
        )
        .unwrap();

    let whisper_root =
        std::env::temp_dir().join(format!("conduit-microphone-whisper-{}", std::process::id()));
    let _ = fs::remove_dir_all(&whisper_root);
    fs::create_dir(&whisper_root).unwrap();
    let whisper_executable = whisper_root.join("whisper-cli");
    let whisper_model = whisper_root.join("model.bin");
    fs::write(
        &whisper_executable,
        "#!/bin/sh\nout=\nwhile [ $# -gt 0 ]; do if [ \"$1\" = --output-file ]; then out=$2; shift 2; else shift; fi; done\nprintf 'Rosehip House, hello\\n' > \"${out}.txt\"\n",
    )
    .unwrap();
    fs::set_permissions(&whisper_executable, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(&whisper_model, b"bounded whisper fixture").unwrap();
    let whisper = crate::hosted_speech_recognition::WhisperDiscovery::inspect(
        &whisper_executable,
        &whisper_model,
    )
    .unwrap();
    let coverage = crate::hosted_language::tests::fixture_coverage(
        &whisper.provider_identity(),
        "en",
        "language/english",
    );
    let whisper = whisper
        .declare_language_coverage(coverage)
        .unwrap()
        .initialize(crate::hosted_speech_recognition::WhisperLimits {
            maximum_audio_bytes: conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32,
            maximum_text_bytes: conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES as u16,
            threads: 1,
            timeout: Duration::from_secs(2),
        })
        .unwrap();

    let config = crate::StdHostConfig {
        host_id: HostId::from("microphone-plan-host"),
        boot_id: BootId::from("microphone-plan-boot"),
        offer_generation: OfferGeneration(1),
    };
    let mut host = crate::StdHost::new_with_microphone(
        config,
        crate::StdHostComposition::reference(),
        microphone,
    )
    .unwrap();
    assert_eq!(host.advertisement().offer_generation, OfferGeneration(2));
    let microphone_base = host
        .advertisement()
        .bases
        .iter()
        .find(|base| {
            base.implementation_id.as_str() == conduit_std_offers::MICROPHONE_CLIP_IMPLEMENTATION
        })
        .unwrap();
    assert_eq!(microphone_base.provider_generation, 2);
    assert_eq!(
        microphone_base.enforcement_class,
        conduit_core::BaseEnforcementClass::Cooperative
    );
    host.attach_whisper_clip_recognizer(whisper).unwrap();

    let mut profiles = crate::installed_std::test_catalog();
    let mut startup = profiles.startup_catalog().unwrap();
    conduit_semantic_catalog::install_microphone_clip_catalogs(&mut startup, &mut profiles)
        .unwrap();
    conduit_tongues::install_speech_recognition_catalog(&mut startup, &mut profiles).unwrap();
    let checked = conduit_plot::check_syntax_document(
        &conduit_plot::parse_syntax_document(
            "plot microphone-whisper {\n microphone: media/capture-microphone-clip\n recognize: speech/recognize-clip(language-request = { language: \"language/english\", variety: none(empty), variety_policy: language_sufficient(empty) })\n text: speech/recognition-to-text\n show: face/text(\"Message\")\n \"capture\" >> microphone.request\n microphone.clip >> recognize.clip\n recognize.result >> text.result\n text.text >> show.text\n}\n",
        ),
        &startup,
    )
    .unwrap();
    let expanded =
        conduit_plot::expand_canonical_plot(&checked, "microphone-whisper", &profiles).unwrap();
    let clip_connection = expanded
        .connections
        .iter()
        .find(|connection| connection.source_port_id.as_str() == "clip")
        .unwrap();
    let mut connection_limits = std::collections::BTreeMap::new();
    connection_limits.insert(
        (
            clip_connection.source_gear_id.clone(),
            clip_connection.source_port_id.clone(),
            clip_connection.sink_gear_id.clone(),
            clip_connection.sink_port_id.clone(),
        ),
        conduit_planner::ConnectionQueueLimits {
            item_capacity: 1,
            byte_capacity: conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32,
        },
    );
    let recognition_connection = expanded
        .connections
        .iter()
        .find(|connection| connection.source_port_id.as_str() == "result")
        .unwrap();
    connection_limits.insert(
        (
            recognition_connection.source_gear_id.clone(),
            recognition_connection.source_port_id.clone(),
            recognition_connection.sink_gear_id.clone(),
            recognition_connection.sink_port_id.clone(),
        ),
        conduit_planner::ConnectionQueueLimits {
            item_capacity: 1,
            byte_capacity: conduit_tongues::MAXIMUM_RECOGNITION_RESULT_BYTES as u32,
        },
    );
    let advertisements = [host.advertisement().clone()];
    let placements =
        conduit_planner::default_expanded_placements(&expanded, &advertisements).unwrap();
    let grant = host
        .microphone_authority_grant("grant/test-microphone-capture")
        .unwrap();
    let plan = conduit_planner::plan_expanded_canonical_with_connection_limits(
        &expanded,
        &advertisements,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        conduit_planner::PlanningOptions {
            connection_bases: &std::collections::BTreeMap::new(),
            line_candidates: &std::collections::BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES as u32,
            authority_grants: &[grant],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &connection_limits,
    )
    .unwrap();
    let planned_microphone = plan.fragments[0]
        .placements
        .iter()
        .find(|placement| {
            placement.implementation_id.as_str()
                == conduit_std_offers::MICROPHONE_CLIP_IMPLEMENTATION
        })
        .unwrap();
    assert_eq!(
        planned_microphone
            .base
            .as_ref()
            .unwrap()
            .provider_generation,
        2
    );
    let report = host
        .run_fragment_to(
            plan.fragments.into_iter().next().unwrap(),
            &mut Vec::new(),
            &mut crate::ThreadTimer,
        )
        .unwrap();
    assert_eq!(report.microphone.len(), 1);
    assert_eq!(report.microphone[0].raw_pcm_bytes, 320);
    assert_eq!(report.speech_recognition.len(), 1);
    assert!(report.speech_recognition[0].text_sha256.is_some());
    fs::remove_dir_all(microphone_root).unwrap();
    fs::remove_dir_all(whisper_root).unwrap();
}

#[path = "hosted_microphone_tests/remote.rs"]
mod remote;

#[test]
fn canonical_arecord_symlink_explicitly_selects_capture_for_discovery_and_audio() {
    let _process = microphone_process();
    let script = format!("#!/bin/sh\nif [ \"$1\" != --capture ]; then printf 'card 9: Playback [Playback], device 0: Output [Output]\\n'; exit 0; fi\nshift\nif [ \"$1\" = -l ]; then printf '{}'; exit 0; fi\ndd if=/dev/zero bs=32 count=1 2>/dev/null\n", listing());
    let (root, executable) = fixture(&script, "multimode");
    let canonical = root.join("aplay");
    fs::rename(&executable, &canonical).unwrap();
    std::os::unix::fs::symlink(&canonical, &executable).unwrap();
    let discovery = AlsaMicrophoneDiscovery::inspect(&executable).unwrap();
    assert_eq!(discovery.executable, canonical);
    assert_eq!(discovery.observations.len(), 1);
    assert_eq!(discovery.observations[0].card_id, "DSP");
    let selected = discovery.observations[0].clone();
    let mut adapter = discovery
        .initialize(
            &selected,
            MicrophoneLimits {
                capture_milliseconds: 1,
                timeout: Duration::from_secs(2),
            },
        )
        .unwrap();
    assert_eq!(adapter.capture(|| false).unwrap(), vec![0; 32]);
    assert_eq!(
        adapter.take_receipt().unwrap().executable_sha256,
        digest_file(&canonical).unwrap()
    );
    fs::remove_dir_all(root).unwrap();
}

#[path = "hosted_microphone_tests/format_conversion.rs"]
mod format_conversion;

#[path = "hosted_microphone_tests/provider_drift.rs"]
mod provider_drift;

#[path = "hosted_microphone_tests/pipe_deadline.rs"]
mod pipe_deadline;

fn pcm_stream_fixture(script: &str, suffix: &str) -> (PathBuf, AlsaMicrophoneAdapter) {
    let (root, discovery) = parsed_fixture(script, suffix);
    let selected = discovery.observations[0].clone();
    let adapter = discovery
        .initialize(
            &selected,
            MicrophoneLimits {
                capture_milliseconds: 1,
                timeout: Duration::from_secs(3),
            },
        )
        .unwrap();
    (root, adapter)
}

#[test]
fn pcm_stream_holds_exact_carriers_until_acknowledged() {
    let _process = microphone_process();
    let (root, mut adapter) = pcm_stream_fixture(
        "#!/bin/sh\ndd if=/dev/zero bs=32 count=1 2>/dev/null\n",
        "pcm-stream",
    );
    let mut stream = adapter.begin_pcm_stream(17, 6, || false).unwrap();
    let mut first = [0; conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN + 12];
    let mut repeat = first;
    let mut extents = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        assert!(Instant::now() < deadline);
        match stream.poll(false).unwrap() {
            MicrophoneStreamStatus::Waiting => std::thread::sleep(Duration::from_millis(1)),
            MicrophoneStreamStatus::Complete => break,
            MicrophoneStreamStatus::Ready(header) => {
                let length = stream.write_next(&mut first).unwrap().unwrap();
                assert_eq!(
                    stream.poll(false).unwrap(),
                    MicrophoneStreamStatus::Ready(header)
                );
                assert_eq!(stream.write_next(&mut repeat).unwrap(), Some(length));
                assert_eq!(&first[..length], &repeat[..length]);
                let (decoded, bytes) =
                    conduit_audio::PcmFrameHeader::decode_frame(&first[..length]).unwrap();
                assert_eq!(decoded, header);
                assert_eq!(header.clock_id(), 17);
                assert!(bytes.iter().all(|&byte| byte == 0));
                extents.push((header.start_frame(), header.frame_count()));
                assert!(stream.acknowledge(header));
                assert!(!stream.acknowledge(header));
            }
        }
    }
    assert_eq!(extents, [(0, 6), (6, 6), (12, 4)]);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn pcm_stream_cancellation_revokes_unadmitted_audio() {
    let _process = microphone_process();
    let (root, mut adapter) = pcm_stream_fixture(
        "#!/bin/sh\ndd if=/dev/zero bs=32 count=1 2>/dev/null\n",
        "pcm-stream-cancel",
    );
    let mut stream = adapter.begin_pcm_stream(19, 6, || false).unwrap();
    let deadline = Instant::now() + Duration::from_secs(4);
    let header = loop {
        assert!(Instant::now() < deadline);
        if let MicrophoneStreamStatus::Ready(header) = stream.poll(false).unwrap() {
            break header;
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    assert_eq!(stream.poll(true), Err(MicrophoneFailure::Cancelled));
    assert_eq!(stream.poll(false), Err(MicrophoneFailure::Cancelled));
    assert_eq!(stream.write_next(&mut []), Ok(None));
    assert!(!stream.acknowledge(header));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn pcm_stream_reports_short_capture_without_a_normal_end() {
    let _process = microphone_process();
    let (root, mut adapter) = pcm_stream_fixture(
        "#!/bin/sh\ndd if=/dev/zero bs=12 count=1 2>/dev/null\n",
        "pcm-stream-short",
    );
    let mut stream = adapter.begin_pcm_stream(21, 6, || false).unwrap();
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        assert!(Instant::now() < deadline);
        match stream.poll(false) {
            Ok(MicrophoneStreamStatus::Waiting) => std::thread::sleep(Duration::from_millis(1)),
            Ok(MicrophoneStreamStatus::Ready(header)) => assert!(stream.acknowledge(header)),
            Err(MicrophoneFailure::ShortCapture) => break,
            other => panic!("unexpected short-capture status: {other:?}"),
        }
    }
    assert_eq!(stream.poll(false), Err(MicrophoneFailure::ShortCapture));
    assert_eq!(stream.write_next(&mut []), Ok(None));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn pcm_stream_reuses_bounded_storage_and_preserves_samples_across_reads() {
    let _process = microphone_process();
    let (root, discovery) = parsed_fixture(
        "#!/bin/sh\ncat \"$(dirname \"$0\")/samples.pcm\"\n",
        "pcm-rolling-storage",
    );
    let frames = 3_200_u64;
    let samples: Vec<_> = (0..frames)
        .flat_map(|frame| (frame as i16).to_le_bytes())
        .collect();
    fs::write(root.join("samples.pcm"), &samples).unwrap();
    let selected = discovery.observations[0].clone();
    let mut adapter = discovery
        .initialize(
            &selected,
            MicrophoneLimits {
                capture_milliseconds: 200,
                timeout: Duration::from_secs(3),
            },
        )
        .unwrap();
    let mut stream = adapter.begin_pcm_stream(23, 311, || false).unwrap();
    stream.mark_initial_gap();
    let mut carrier = [0; conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN + 622];
    let mut received = 0;
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        assert!(Instant::now() < deadline);
        match stream.poll(false).unwrap() {
            MicrophoneStreamStatus::Waiting => std::thread::sleep(Duration::from_millis(1)),
            MicrophoneStreamStatus::Complete => break,
            MicrophoneStreamStatus::Ready(header) => {
                assert_eq!(header.start_frame(), received as u64 / 2);
                assert_eq!(header.discontinuity(), received == 0);
                let length = stream.write_next(&mut carrier).unwrap().unwrap();
                let (_, payload) = conduit_audio::PcmFrameHeader::decode_frame(&carrier[..length]).unwrap();
                assert_eq!(payload, &samples[received..received + payload.len()]);
                received += payload.len();
                assert!(stream.acknowledge(header));
            }
        }
    }
    assert_eq!(received, samples.len());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn capture_overrun_refuses_both_clips_and_staged_stream_audio() {
    let _process = microphone_process();
    let (clip_root, mut adapter) = pcm_stream_fixture(
        "#!/bin/sh\ndd if=/dev/zero bs=32 count=1 2>/dev/null\nprintf 'overrun!!! (at least 1.000 ms long)\n' >&2\n",
        "pcm-overrun-clip",
    );
    assert_eq!(
        adapter.capture(|| false),
        Err(MicrophoneFailure::CaptureDiscontinuity)
    );
    assert!(adapter.take_receipt().is_none());
    fs::remove_dir_all(clip_root).unwrap();

    let (root, mut adapter) = pcm_stream_fixture(
        r#"#!/bin/sh
dd if=/dev/zero bs=12 count=1 2>/dev/null
while [ ! -f "$(dirname "$0")/overrun" ]; do sleep 0.01; done
printf 'overrun!!! (at least 1.000 ms long)\n' >&2
exit 1
"#,
        "pcm-overrun-held",
    );
    let mut stream = adapter.begin_pcm_stream(27, 6, || false).unwrap();
    let deadline = Instant::now() + Duration::from_secs(4);
    let header = loop {
        assert!(Instant::now() < deadline);
        if let MicrophoneStreamStatus::Ready(header) = stream.poll(false).unwrap() {
            break header;
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    fs::write(root.join("overrun"), b"").unwrap();
    loop {
        assert!(Instant::now() < deadline);
        match stream.poll(false) {
            Ok(MicrophoneStreamStatus::Ready(repeat)) => assert_eq!(repeat, header),
            Err(MicrophoneFailure::CaptureDiscontinuity) => break,
            other => panic!("unexpected overrun status: {other:?}"),
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(stream.write_next(&mut []), Ok(None));
    assert!(!stream.acknowledge(header));
    fs::remove_dir_all(root).unwrap();
}

#[path = "hosted_microphone_tests/standing.rs"]
mod standing;
