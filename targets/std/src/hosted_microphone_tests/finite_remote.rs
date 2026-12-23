//! A finite selected provider sends exact PCM into a normal speech adapter Cord.
use super::*;
use crate::{StdHost, StdHostComposition, StdHostConfig};
use conduit_audio::PcmFrameHeader;
use conduit_kernel::scheduler::SchedulerStatus;
use std::collections::BTreeMap;

#[test]
fn finite_remote_microphone_stream_reaches_planned_speech_window_before_exit() {
    planned_window();
}

pub(crate) fn planned_window() -> Vec<u8> {
    let _process = microphone_process();
    let (root, discovery) = parsed_fixture(
        "#!/bin/sh\ndd if=\"$0.pcm\" bs=1280 count=1 status=none\nwhile [ ! -f \"$0.go\" ]; do sleep .01; done\ndd if=\"$0.pcm\" bs=1280 skip=1 status=none\n",
        "planned-finite-pcm",
    );
    let selected = discovery.observations[0].clone();
    let adapter = discovery
        .initialize(
            &selected,
            MicrophoneLimits {
                capture_milliseconds: 801,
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

    run_window(host, root, None)
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[path = "selected_image.rs"]
mod selected_image;

fn run_window(mut host: StdHost, root: PathBuf, endpoint: Option<&str>) -> Vec<u8> {
    let tone: Vec<_> = (0..12_816)
        .flat_map(|i| ((8000.0 * (i as f64 * 0.13).sin()) as i16).to_le_bytes())
        .collect();
    fs::write(root.join("arecord.pcm"), &tone).unwrap();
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
    let plan_with = |authority_grants: &[conduit_core::AuthorityGrant]| {
        conduit_planner::plan_expanded_canonical_with_connection_limits(
            &expanded,
            &advertisements,
            &placements,
            &[BaseImplementationId::from("conduit.base/local@1")],
            conduit_planner::PlanningOptions {
                connection_bases: &BTreeMap::new(),
                line_candidates: &BTreeMap::new(),
                connection_item_capacity: 1,
                connection_byte_capacity: maximum,
                authority_grants,
                protected_resource_grants: &[],
                line_offers: &[],
            },
            &connection_limits,
        )
    };
    if endpoint.is_some() {
        assert!(plan_with(&[]).is_err());
        let mut stale = grant.clone();
        stale.boot_id = "boot/previous".into();
        assert!(plan_with(&[stale]).is_err());
        assert!(!root.join("arecord.capture").exists());
    }
    let plan = plan_with(std::slice::from_ref(&grant)).unwrap();
    let [fragment] = plan.fragments.as_slice() else {
        panic!("expected one admitted local fragment");
    };
    if let Some(endpoint) = endpoint {
        let mic = fragment
            .placements
            .iter()
            .find(|p| {
                p.implementation_id.as_str()
                    == conduit_std_offers::FINITE_MICROPHONE_PCM_IMPLEMENTATION
            })
            .unwrap();
        assert_eq!(mic.host_id, grant.host_id);
        assert_eq!(mic.boot_id, grant.boot_id);
        assert_eq!(mic.offer_generation, advertisements[0].offer_generation);
        assert_eq!(mic.capability_id, grant.capability_id);
        assert!(mic.base.is_some());
        assert!(mic.resources.iter().any(|r| r.pool_id.as_str() == endpoint));
        assert!(mic.authority.iter().any(|a| a.grant_id == grant.grant_id));
    }
    let projected = if endpoint.is_some() {
        let observed = host.kernel_resources.image_memory_observer();
        let baseline = observed.load(Ordering::Acquire);
        let mut members = start_member(&mut host, plan);
        assert_eq!(members.len(), 1);
        assert!(!root.join("arecord.capture").exists());
        let projected = stream(&mut host, &mut members[0], &root, &tone);
        host.release_committed_member_fragments(&mut members)
            .unwrap();
        assert!(members.is_empty());
        // The ticket still owns its collection backing after its fragments retire.
        drop(members);
        assert_eq!(observed.load(Ordering::Acquire), baseline);
        assert_eq!(
            fs::read(root.join("arecord.capture")).unwrap(),
            b"capture\n"
        );
        projected
    } else {
        let mut remote = host.prepare_remote_fragment(fragment).unwrap();
        let projected = stream(&mut host, &mut remote, &root, &tone);
        host.release_remote_fragment(remote).unwrap();
        projected
    };
    fs::remove_dir_all(root).unwrap();
    projected
}

fn start_member(host: &mut StdHost, plan: conduit_core::Plan) -> crate::CommittedMemberFragments {
    use conduit_body::{
        Body, BodyBiographyEvidence, BodyMembership, BodyPlan, BodyPlotPlan, ResidentPlot,
    };
    let plot = ResidentPlot::new(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
    );
    let body = Body::born(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
        1,
        "born".into(),
    )
    .unwrap();
    let (awake, wake) = body.wake(1, "woke".into()).unwrap();
    let plan = BodyPlan::seal(&wake, vec![BodyPlotPlan { plot, plan }]).unwrap();
    let mut owner = StdHost::new();
    let play = owner.prospective_body_play(&wake, &plan).unwrap();
    let mut ticket = host
        .prepare_member_fragments(&wake, &plan, &play, None, &mut crate::ThreadTimer)
        .unwrap();
    let (ack, started) = owner
        .acknowledge_member_fragment_preparations(
            &wake,
            &plan,
            &[(host.advertisement(), ticket.receipt())],
        )
        .unwrap();
    assert_eq!(ack, play);
    let membership = BodyMembership::new(body.body_id.clone()).unwrap();
    let mut history = BodyBiographyEvidence::born(body, membership, "microphone".into()).unwrap();
    let sequence = history.records.last().unwrap().sequence + 1;
    history.append_wake(awake, started, sequence).unwrap();
    let startup =
        crate::body_execution::CommittedBodyStartup::from_retained(&history, &plan, &play).unwrap();
    host.commit_member_fragment_preparation(&mut ticket, &plan, &startup)
        .unwrap()
}

fn stream(
    host: &mut StdHost,
    remote: &mut crate::AdmittedRemoteFragment,
    root: &Path,
    tone: &[u8],
) -> Vec<u8> {
    let mut blocks = Vec::new();
    let mut pcm = Vec::new();
    let mut first_header = None;
    let started = Instant::now();
    let mut window_closed = false;
    while started.elapsed() < Duration::from_secs(4) {
        if host
            .poll_remote_finite_microphone(remote, || false)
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
                first_header.get_or_insert(header);
                pcm.extend_from_slice(payload);
                blocks.push((
                    header.clock_id(),
                    header.start_frame(),
                    header.frame_count(),
                ));
                if blocks.len() == 1 {
                    let (interval, _) = sample_interval(header, payload);
                    let qualified = host
                        .qualify_remote_microphone_interval(remote, interval)
                        .unwrap();
                    assert_eq!(format!("{qualified:?}"), "QualifiedRecognitionInterval(..)");
                    let (future, _) = sample_interval(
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
                        .qualify_remote_microphone_interval(remote, future)
                        .is_none());
                    assert!(!root.join("arecord.go").exists());
                    fs::write(root.join("arecord.go"), b"").unwrap();
                }
            }
            assert!(
                remote.complete_portable_host_call(request).unwrap()
                    || host
                        .complete_remote_microphone_host_call(remote, request, || false)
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
    assert_eq!(blocks.len(), 21);
    let clock = blocks[0].0;
    assert_ne!(clock, 0);
    for (i, &block) in blocks.iter().enumerate() {
        assert_eq!(
            block,
            (clock, i as u64 * 640, if i == 20 { 16 } else { 640 })
        );
    }
    assert_eq!(pcm, tone);
    let (interval, mut clip) = sample_interval(first_header.unwrap(), &pcm);
    let bound = host
        .qualify_remote_microphone_interval(remote, interval)
        .unwrap();
    let converter = PreparedRecognitionWindow::prepare().unwrap();
    let mut tensor = vec![0xaa; 64_000];
    let window = bound.project(&converter, &clip, 441, &mut tensor).unwrap();
    assert_eq!(window.source(), bound);
    assert_eq!((window.offset(), window.frames()), (441, 16_000));
    assert!(tensor.iter().any(|&b| b != 0));
    let projected = tensor.clone();
    *clip.last_mut().unwrap() ^= 1;
    assert_eq!(
        bound.project(&converter, &clip, 441, &mut tensor),
        Err(WindowRefusal::DifferentClip)
    );
    assert_eq!(tensor, projected);
    remote.retire_finite_microphone();
    assert!(host
        .qualify_remote_microphone_interval(remote, interval)
        .is_none());
    projected
}

// Derive the recognition interval from the exact PCM delivered to the
// planned window, before a recognizer or speaker encoder has completed.
fn sample_interval(header: PcmFrameHeader, payload: &[u8]) -> (RecognitionInterval, Vec<u8>) {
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
    clip.truncate(len);
    (
        evidence.bind_recognition_clip(&clip).unwrap().interval(),
        clip,
    )
}
