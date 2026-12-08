use crate::hosted_speech_recognition::{
    WhisperLimits,
    tests::{discover, fixture},
};
use std::{fs, os::unix::fs::PermissionsExt, time::Duration};

#[test]
fn recognition_microphone_and_checked_speaker_attach_in_every_order() {
    for order in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        let (root, executable, model) = fixture("#!/bin/sh\nexit 99\n");
        let whisper = discover(&executable, &model)
            .initialize(WhisperLimits::clip_recognition(1, Duration::from_secs(2)))
            .unwrap();
        let identity = whisper.provider_identity();
        let mic_exe = root.join("arecord");
        fs::write(&mic_exe,"#!/bin/sh\nif [ \"$2\" = -l ]; then printf 'card 999: Fixture [Fixture], device 0: Capture [Capture]\\n'; exit 0; fi\nexit 97\n").unwrap();
        fs::set_permissions(&mic_exe, fs::Permissions::from_mode(0o700)).unwrap();
        let discovery =
            crate::hosted_microphone::AlsaMicrophoneDiscovery::inspect(&mic_exe).unwrap();
        let observation = discovery.observations[0].clone();
        let mic = discovery
            .initialize(
                &observation,
                crate::hosted_microphone::MicrophoneLimits {
                    capture_milliseconds: 1,
                    timeout: Duration::from_secs(2),
                },
            )
            .unwrap();
        let mut host = crate::StdHost::new_with_config(crate::StdHostConfig {
            host_id: "host/recognition-order".into(),
            boot_id: "boot/recognition-order".into(),
            offer_generation: conduit_core::OfferGeneration(1),
        });
        let mut mic = Some(mic);
        let mut whisper = Some(whisper);
        for step in order {
            match step {
                0 => host.attach_microphone(mic.take().unwrap()).unwrap(),
                1 => host
                    .attach_whisper_clip_recognizer(whisper.take().unwrap())
                    .unwrap(),
                _ => {
                    let playback = crate::hosted_audio::HostedPlaybackSelection::from_observation(
                        crate::hosted_audio::AlsaPlaybackObservation {
                            card_index: 999,
                            card_id: "Fixture".into(),
                            card_name: "Fixture".into(),
                            device: 0,
                            device_name: "Output".into(),
                            base_identity: "fixture/output".into(),
                        },
                        host.advertisement().boot_id.clone(),
                        host.advertisement().offer_generation,
                    )
                    .with_executable_sha256("ab".repeat(32))
                    .unwrap();
                    host.attach_selected_playback(playback).unwrap();
                }
            }
        }
        let ad = host.advertisement();
        assert_eq!(ad.offer_generation, conduit_core::OfferGeneration(3));
        assert_eq!(ad.bases.len(), 3);
        let recognized = ad
            .bases
            .iter()
            .find(|b| {
                b.implementation_id.as_str()
                    == conduit_std_offers::WHISPER_CLIP_SPEECH_IMPLEMENTATION
            })
            .unwrap();
        assert_eq!(recognized.lifecycle, conduit_core::BaseLifecycle::Ready);
        assert_eq!(recognized.provider_instance_id.as_str(), identity);
        assert_eq!(
            host.playback.as_ref().unwrap().offer_generation,
            ad.offer_generation
        );
        let pools: std::collections::BTreeSet<_> =
            ad.resources.iter().map(|p| &p.pool_id).collect();
        assert_eq!(pools.len(), ad.resources.len());
        let caps: std::collections::BTreeSet<_> =
            ad.capabilities.iter().map(|c| &c.capability_id).collect();
        assert_eq!(caps.len(), ad.capabilities.len());
        drop(host);
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn recognition_attachment_refuses_active_reservations_and_duplicates_without_mutation() {
    let (root, executable, model) = fixture("#!/bin/sh\nexit 99\n");
    let adapter = || {
        discover(&executable, &model)
            .initialize(WhisperLimits::clip_recognition(1, Duration::from_secs(2)))
            .unwrap()
    };
    let mut host = crate::StdHost::new();
    let before = host.advertisement().clone();
    let cap = before
        .capabilities
        .iter()
        .find(|c| c.resource_requirements.is_empty())
        .unwrap();
    let reserved = host
        .kernel_resources
        .reserve_pool_member(
            &before,
            "plan/recognition-reservation-fixture".into(),
            &cap.capability_id,
            &[],
        )
        .unwrap();
    assert!(host.attach_whisper_clip_recognizer(adapter()).is_err());
    assert_eq!(host.advertisement(), &before);
    host.kernel_resources.release(reserved).unwrap();
    host.attach_whisper_clip_recognizer(adapter()).unwrap();
    let attached = host.advertisement().clone();
    assert!(host.attach_whisper_clip_recognizer(adapter()).is_err());
    assert_eq!(host.advertisement(), &attached);
    drop(host);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn whisper_worker_emits_committed_clip_turns_before_play_closes() {
    let (root, executable, model) = fixture(
        "#!/bin/sh\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = --output-file ]; then out=$2; shift 2; else shift; fi\ndone\nprintf 'Pete, hello\\n' > \"${out}.txt\"\n",
    );
    let mut owner = crate::StdHost::new();
    owner
        .attach_whisper_clip_recognizer(
            discover(&executable, &model)
                .initialize(WhisperLimits::clip_recognition(1, Duration::from_secs(2)))
                .unwrap(),
        )
        .unwrap();
    committed_clip_play(
        owner,
        [
            (320, vec![1; 320], "Pete, hello"),
            (640, vec![1; 320], "Pete, hello"),
        ],
        false,
    );
    fs::remove_dir_all(root).unwrap();
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
#[ignore = "requires reviewed Whisper executable, model, and synthetic PCM clips"]
fn reviewed_whisper_worker_emits_two_committed_clip_turns() {
    let path = |key| std::path::PathBuf::from(std::env::var_os(key).unwrap());
    let executable = path("PETE_REAL_WHISPER_EXECUTABLE");
    let model = path("PETE_REAL_WHISPER_MODEL");
    let clips = path("PETE_REAL_WHISPER_CLIPS");
    let limits = WhisperLimits::clip_recognition(1, Duration::from_secs(20));
    let owner = checked_replay_owner(&executable, &model, limits);
    let turns = committed_clip_play(
        owner,
        [
            (
                320,
                fs::read(clips.join("addressed-c.pcm")).unwrap(),
                "Pete, what did I just ask you?",
            ),
            (
                32_000,
                fs::read(clips.join("addressed-d.pcm")).unwrap(),
                "Pete, tell me your name.",
            ),
        ],
        true,
    );
    if let Some(output) = std::env::var_os("PETE_REAL_WHISPER_TURN_OUTPUT") {
        let output = std::path::PathBuf::from(output);
        fs::create_dir(&output).unwrap();
        for (index, bytes) in turns.into_iter().enumerate() {
            fs::write(output.join(format!("turn-{index}.bin")), bytes).unwrap();
        }
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn checked_replay_owner(
    executable: &std::path::Path,
    model: &std::path::Path,
    limits: WhisperLimits,
) -> crate::StdHost {
    use crate::image_initialization::{InitialBases, InitialWhisper, checked_recognizer_fixture};
    use conduit_plot::rust_binding::NativeRustBinding;
    let (root, _, _) = fixture("#!/bin/sh\nexit 99\n");
    let coverage_file = root.join("coverage.native");
    let discovery = discover(executable, model);
    fs::write(
        &coverage_file,
        discovery.coverage.clone().unwrap().encode().unwrap(),
    )
    .unwrap();
    let (checked, image) = checked_recognizer_fixture::build(
        executable,
        model,
        &coverage_file,
        &discovery,
        limits,
        768 * 1024 * 1024,
    );
    let config = crate::StdHostConfig {
        host_id: "host/recognizer".into(),
        boot_id: "boot/recognizer".into(),
        offer_generation: conduit_core::OfferGeneration(1),
    };
    let adapter = discovery.initialize(limits).unwrap();
    let recognition = InitialWhisper::prepare(&config, &image, &checked, adapter).unwrap();
    let owner = crate::StdHost::from_selected_initial_bases(
        config,
        &image,
        &conduit_workspace_make::catalog(),
        InitialBases {
            recognition: Some(recognition),
            ..InitialBases::default()
        },
    )
    .unwrap();
    println!(
        "checked configuration={} IMAGE={}",
        checked.configuration_id(),
        image.manifest.image_id
    );
    fs::remove_dir_all(root).unwrap();
    owner
}

fn committed_clip_play(
    mut owner: crate::StdHost,
    inputs: [(u64, Vec<u8>, &str); 2],
    funded: bool,
) -> Vec<Vec<u8>> {
    use conduit_audio::{
        PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation, encode_pcm_clip,
    };
    use conduit_core::{BaseImplementationId, ConnectionTrack, PortDirection, kind_id};
    use conduit_kernel::scheduler::{RemoteIngressOutcome, SchedulerStatus};
    use conduit_planner::{ConnectionQueueLimits, ForeBoundaryKey, PlanningOptions};
    use conduit_plot::rust_binding::NativeRustBinding;
    use std::collections::BTreeMap;

    let mut startup = conduit_plot::StartupCatalog::new();
    let mut catalog = conduit_plot::ProfileCatalog::new();
    conduit_tongues::install_speech_recognition_catalog(&mut startup, &mut catalog).unwrap();
    startup
        .insert_value_kind_alias("PcmClip", kind_id(conduit_audio::AUDIO_PCM_CLIP_INFO_ID))
        .unwrap();
    let language = crate::hosted_language::language_request_literal(
        &crate::hosted_language::tests::request("language/english"),
    );
    let source = format!(
        "plot main (\n >> clips: PcmClip...|\n turns: CommittedClipTurn...| >>\n) {{\n recognize: speech/recognize-committed-clips(language-request = {language})\n clips >> recognize.clip\n recognize.turns >> turns\n}}"
    );
    let source = if funded {
        source.replace(" turns: CommittedClipTurn...| >>", " turns: CommittedClipTurn...| >>\n utterances: Text...| >>")
            .replace(" recognize.turns >> turns", " recognize.turns >> turns\n address: speech/addressed-clip-to-text(address = \"Pete\")\n recognize.turns >> address.message\n address.text >> utterances")
    } else {
        source
    };
    let checked = conduit_plot::check_syntax_document(
        &conduit_plot::parse_syntax_document(&source),
        &startup,
    )
    .unwrap();
    let authoring =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, "main", &catalog).unwrap();
    let advertisements = [owner.advertisement().clone()];
    let placements =
        conduit_planner::default_expanded_placements(&authoring.expanded, &advertisements).unwrap();
    let mut boundaries: BTreeMap<_, _> = [
        (
            "clips",
            PortDirection::Input,
            conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32,
        ),
        (
            "turns",
            PortDirection::Output,
            conduit_tongues::MAXIMUM_COMMITTED_CLIP_TURN_BYTES,
        ),
    ]
    .into_iter()
    .map(|(port, direction, byte_capacity)| {
        (
            ForeBoundaryKey {
                direction,
                front_port_id: port.into(),
                track: ConnectionTrack::Payload,
            },
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity,
            },
        )
    })
    .collect();
    if funded {
        boundaries.insert(
            ForeBoundaryKey {
                direction: PortDirection::Output,
                front_port_id: "utterances".into(),
                track: ConnectionTrack::Payload,
            },
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES as u32,
            },
        );
    }
    let plan = conduit_planner::plan_expanded_authoring_with_connection_limits(
        &authoring,
        &advertisements,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: conduit_tongues::MAXIMUM_COMMITTED_CLIP_TURN_BYTES,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &BTreeMap::new(),
        &boundaries,
    )
    .unwrap();
    let fragment = &plan.fragments[0];
    assert!(
        fragment
            .placements
            .iter()
            .any(|placement| placement.implementation_id.as_str()
                == conduit_std_offers::WHISPER_COMMITTED_CLIPS_IMPLEMENTATION)
    );
    if !funded {
        crate::InstalledRemoteFragment::prove_inline_whisper_driver_backing(fragment);
        crate::InstalledRemoteFragment::prove_sparse_whisper_language_storage(fragment);
    }
    let memory = funded.then(|| owner.kernel_resources.image_memory_observer());
    use std::sync::atomic::Ordering;
    let baseline = memory.as_ref().map(|meter| meter.load(Ordering::Acquire));
    let mut play = if funded {
        use conduit_body::{
            Body, BodyPlan, BodyPlayIdentity, BodyPlotPlan, BodyWorkset, PreparedBodyFragment,
            ResidentPlot,
        };
        let plot = ResidentPlot::new(
            plan.source_document_id.clone(),
            plan.checked_plot_id.clone(),
        );
        let body = Body::born_with_plots(
            BodyWorkset::from_plots([plot.clone()]).unwrap(),
            1,
            "whisper/born".into(),
        )
        .unwrap();
        let wake = body.wake(1, "whisper/wake".into()).unwrap().1;
        let plan = BodyPlan::seal(
            &wake,
            vec![BodyPlotPlan {
                plot,
                plan: plan.clone(),
            }],
        )
        .unwrap();
        let identity = BodyPlayIdentity::bind(&plan, 1);
        let scope =
            PreparedBodyFragment::prepare_for_host(&wake, &plan, &identity, owner.advertisement())
                .unwrap();
        let probe = crate::allocation_probe::begin();
        let play = owner.prepare_funded_remote_fragment(scope).unwrap();
        let requested = probe.finish_bytes();
        let leased = memory.as_ref().unwrap().load(Ordering::Acquire) - baseline.unwrap();
        assert!(
            requested <= leased,
            "Whisper requested {requested} against {leased} leased bytes"
        );
        println!("Whisper IMAGE preparation requested={requested} leased={leased}");
        play
    } else {
        owner.prepare_remote_fragment(fragment).unwrap()
    };
    let mut previous = None;
    let mut committed = Vec::with_capacity(inputs.len());
    let track = ConnectionTrack::Payload;
    for (sequence, (first_frame, pcm, expected)) in inputs.into_iter().enumerate() {
        assert!(!pcm.is_empty() && pcm.len().is_multiple_of(2));
        let block_frames = usize::from(conduit_audio::MAXIMUM_PCM_FRAMES_PER_BLOCK);
        let mut frames = Vec::new();
        for (index, samples) in pcm.chunks(block_frames * 2).enumerate() {
            let frame = PcmFrameHeader::new(
                PcmSampleRepresentation::Signed16LittleEndian,
                16_000,
                PcmChannelLayout::Mono,
                (samples.len() / 2).try_into().unwrap(),
                7,
                first_frame + (index * block_frames) as u64,
                false,
            )
            .unwrap()
            .encode_frame(samples)
            .unwrap();
            frames.push(frame);
        }
        let frame_slices: Vec<_> = frames.iter().map(Vec::as_slice).collect();
        let clip = encode_pcm_clip(&frame_slices).unwrap();
        let sequence = sequence as u64;
        assert_eq!(
            play.admit_external_fore("clips", track, sequence, &clip)
                .unwrap(),
            RemoteIngressOutcome::Accepted { sequence }
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(22);
        let turn = loop {
            assert!(
                std::time::Instant::now() < deadline,
                "Whisper turn timed out"
            );
            assert_ne!(play.step().unwrap(), SchedulerStatus::Drained);
            if let Some(request) = play.next_host_request() {
                assert!(
                    play.begin_whisper_window(request, owner.speech_recognition.as_mut(), || false)
                        .unwrap()
                );
            }
            play.poll_whisper_window(owner.speech_recognition.as_mut())
                .unwrap();
            if let Some(value) = play.take_external_fore("turns", track).unwrap() {
                let turn = conduit_tongues::CommittedClipTurn::decode(&value.bytes).unwrap();
                committed.push(value.bytes.to_vec());
                break turn;
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        if funded {
            let utterance = (0..16)
                .find_map(|_| {
                    play.step().unwrap();
                    play.take_external_fore("utterances", track).unwrap()
                })
                .expect("addressed clip forwards the utterance");
            assert_eq!(
                utterance.bytes.as_slice(),
                expected.strip_prefix("Pete, ").unwrap().as_bytes()
            );
        }
        assert_eq!(turn.message().text, expected);
        assert_ne!(previous.as_ref(), Some(&turn.message().turn_identity));
        previous = Some(turn.message().turn_identity.clone());
        assert_eq!(
            (
                *turn.sample_clock(),
                *turn.first_frame(),
                *turn.frame_count()
            ),
            (7, first_frame, (pcm.len() / 2) as u32)
        );
        println!(
            "Turn {} committed {} frames from frame {} with identity {}",
            sequence,
            turn.frame_count(),
            turn.first_frame(),
            turn.message().turn_identity
        );
    }
    play.close_external_fore("clips", track).unwrap();
    assert!(
        (0..32).any(|_| play.step().unwrap() == SchedulerStatus::Drained),
        "closed recognition Play did not drain"
    );
    println!(
        "Whisper fixture Plan {} Play {} drained",
        fragment.plan_id.as_str(),
        play.identity().active_play_id.as_str()
    );
    owner.release_remote_fragment(play).unwrap();
    assert_eq!(
        memory.as_ref().map(|meter| meter.load(Ordering::Acquire)),
        baseline
    );
    committed
}
