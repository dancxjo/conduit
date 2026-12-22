//! A finite selected provider sends exact PCM into a normal speech adapter Cord.
use super::*;
use crate::{StdHost, StdHostComposition, StdHostConfig};
use conduit_audio::PcmFrameHeader;
use conduit_kernel::scheduler::SchedulerStatus;
use std::collections::BTreeMap;

#[test]
fn finite_remote_microphone_stream_reaches_planned_speech_window_before_exit() {
    let _process = microphone_process();
    let (root, discovery) = parsed_fixture(
        "#!/bin/sh\ndd if=/dev/zero bs=1280 count=1 status=none\nwhile [ ! -f \"$0.go\" ]; do sleep .01; done\ndd if=/dev/zero bs=32 count=1 status=none\n",
        "planned-finite-pcm",
    );
    let selected = discovery.observations[0].clone();
    let adapter = discovery
        .initialize(
            &selected,
            MicrophoneLimits {
                capture_milliseconds: 41,
                timeout: Duration::from_secs(2),
            },
        )
        .unwrap();
    let mut host = StdHost::new_with_composition(
        StdHostConfig {
            host_id: HostId::from("host/finite-pcm-fixture"),
            boot_id: BootId::from("boot/finite-pcm-fixture"),
            offer_generation: OfferGeneration(1),
        },
        StdHostComposition::reference(),
    );
    let speech = conduit_std_offers::speech_window_to_clip_std_offer();
    if !host.advertisement.capabilities.contains(&speech) {
        host.advertisement.capabilities.push(speech);
    }
    host.attach_remote_finite_microphone(adapter).unwrap();
    assert!(host.microphone_authority_grant("grant/clip").is_err());

    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profiles = conduit_plot::ProfileCatalog::new();
    conduit_semantic_catalog::install_text_pipeline_catalogs(&mut startup, &mut profiles).unwrap();
    conduit_semantic_catalog::install_microphone_pcm_catalogs(&mut startup, &mut profiles).unwrap();
    conduit_tongues::install_speech_recognition_catalog(&mut startup, &mut profiles).unwrap();
    let source = r#"plot finite-microphone {
          microphone: media/capture-microphone-pcm
          window: speech/window-to-clip
          "capture" >> microphone.request
          microphone.pcm >> window.frames
        }."#;
    let checked =
        conduit_plot::check_syntax_document(&conduit_plot::parse_syntax_document(source), &startup)
            .unwrap();
    let expanded =
        conduit_plot::expand_canonical_plot(&checked, "finite-microphone", &profiles).unwrap();
    let advertisements = [host.advertisement().clone()];
    let placements =
        conduit_planner::default_expanded_placements(&expanded, &advertisements).unwrap();
    let grant = host
        .finite_microphone_authority_grant("grant/finite-pcm-fixture")
        .unwrap();
    let maximum = conduit_std_offers::FINITE_MICROPHONE_PCM_BLOCK_BYTES;
    let connection_limits = expanded
        .connections
        .iter()
        .map(|connection| {
            let byte_capacity = match connection.sink_port_id.as_str() {
                "request" => 64,
                "frames" => maximum,
                other => panic!("unexpected fixture port {other}"),
            };
            (
                (
                    connection.source_gear_id.clone(),
                    connection.source_port_id.clone(),
                    connection.sink_gear_id.clone(),
                    connection.sink_port_id.clone(),
                ),
                conduit_planner::ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity,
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
            connection_byte_capacity: maximum,
            authority_grants: &[grant],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &connection_limits,
    )
    .unwrap();
    let [fragment] = plan.fragments.as_slice() else {
        panic!("expected one admitted local fragment");
    };
    let mut remote = host.prepare_remote_fragment(fragment).unwrap();
    let mut blocks = Vec::new();
    let started = Instant::now();
    let mut window_closed = false;
    while started.elapsed() < Duration::from_secs(4) {
        if host
            .poll_remote_finite_microphone(&mut remote, || false)
            .unwrap()
        {
            continue;
        }
        if let Some(request) = remote.next_host_request() {
            let view = remote.host_request_view(request).unwrap();
            let closes_window =
                view.contract_id.as_str() == conduit_std_offers::SPEECH_WINDOW_CLOSE_OPERATION;
            if view.contract_id.as_str() == conduit_std_offers::SPEECH_WINDOW_PUSH_OPERATION {
                let (header, payload) = PcmFrameHeader::decode_frame(view.input).unwrap();
                assert!(payload.iter().all(|byte| *byte == 0));
                blocks.push((
                    header.clock_id(),
                    header.start_frame(),
                    header.frame_count(),
                ));
                if blocks.len() == 1 {
                    let interval = sample_interval(header, payload);
                    let qualified = host
                        .qualify_remote_microphone_interval(&remote, interval)
                        .unwrap();
                    assert_eq!(format!("{qualified:?}"), "QualifiedRecognitionInterval(..)");
                    let future = sample_interval(
                        PcmFrameHeader::new(
                            conduit_audio::PcmSampleRepresentation::Signed16LittleEndian,
                            16000,
                            conduit_audio::PcmChannelLayout::Mono,
                            640,
                            header.clock_id(),
                            1,
                            false,
                        )
                        .unwrap(),
                        payload,
                    );
                    assert!(host
                        .qualify_remote_microphone_interval(&remote, future)
                        .is_none());
                    assert!(!root.join("arecord.go").exists());
                    fs::write(root.join("arecord.go"), b"").unwrap();
                }
            }
            assert!(
                remote.complete_portable_host_call(request).unwrap()
                    || host
                        .complete_remote_microphone_host_call(&mut remote, request, || false)
                        .unwrap()
            );
            if closes_window {
                window_closed = true;
                break;
            }
            continue;
        }
        match remote.step().unwrap() {
            SchedulerStatus::Progress { .. } => {}
            SchedulerStatus::Idle => std::thread::sleep(Duration::from_millis(2)),
            status => panic!("unexpected finite capture status: {status:?}"),
        }
    }
    assert!(window_closed, "PCM window never closed after {blocks:?}");
    let [first, tail] = blocks.as_slice() else {
        panic!("capture did not deliver both planned PCM blocks: {blocks:?}");
    };
    assert_ne!(first.0, 0);
    assert_eq!(*first, (tail.0, 0, 640));
    assert_eq!(*tail, (first.0, 640, 16));
    host.release_remote_fragment(remote).unwrap();
    fs::remove_dir_all(root).unwrap();
}

// Derive the recognition interval from the exact PCM delivered to the
// planned window, before a recognizer or speaker encoder has completed.
fn sample_interval(header: PcmFrameHeader, payload: &[u8]) -> RecognitionInterval {
    let clock = header.clock_id();
    let first = header.start_frame();
    let mut evidence = PlaybackEchoEvidence::new(7, clock, first).unwrap();
    let mut projection = PreparedPlaybackProjection::new(
        7,
        clock,
        conduit_audio::PcmRenderAlignmentBounds {
            acoustic_delay_ns: 0,
            acoustic_uncertainty_ns: 0,
            maximum_anchor_distance_frames: 1,
            maximum_uncertainty_frames: 0,
        },
        [0; PLAYBACK_FILTER_TAPS],
    )
    .unwrap();
    let raw = payload
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(i16::from_le_bytes)
        .collect::<Vec<_>>();
    let mut derived = vec![0; raw.len()];
    for (n, (input, output)) in raw
        .chunks(MAXIMUM_RECOGNITION_PROJECTION_FRAMES)
        .zip(derived.chunks_mut(MAXIMUM_RECOGNITION_PROJECTION_FRAMES))
        .enumerate()
    {
        projection
            .project_with_echo_evidence(
                first + (n * MAXIMUM_RECOGNITION_PROJECTION_FRAMES) as u64,
                input,
                None,
                output,
                &mut evidence,
            )
            .unwrap();
    }
    assert_eq!(raw, derived);
    let mut clip = vec![0; conduit_audio::MAXIMUM_PCM_CLIP_BYTES];
    let len = conduit_audio::encode_contiguous_pcm_clip_into(header, payload, &mut clip).unwrap();
    evidence
        .bind_recognition_clip(&clip[..len])
        .unwrap()
        .interval()
}
