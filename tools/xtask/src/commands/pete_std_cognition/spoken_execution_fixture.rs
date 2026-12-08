//! End-to-end proof through one standalone fragment and an in-process PCM sink.
use super::*;
use conduit_kernel::scheduler::{RemoteIngressOutcome, SchedulerStatus};
use conduit_std_host::AdmittedRemoteFragment;

#[path = "parallel_plot_fixture.rs"]
pub(super) mod parallel_plot_fixture;

pub(super) fn execute(
    host: &mut StdHost,
    authoring: &conduit_plot::ExpandedAuthoringPlot,
    plan: &PlanFragment,
) {
    let body = context(authoring).unwrap();
    let mut play = host.prepare_remote_fragment(plan).unwrap();
    let play_id = play.identity().active_play_id.clone();
    let mut episodes = Vec::new();
    let payload = ConnectionTrack::Payload;
    let body_bytes = conduit_chat::encode_body_conversation_context(&body).unwrap();
    assert_eq!(
        play.admit_external_fore("context", payload, 0, &body_bytes)
            .unwrap(),
        RemoteIngressOutcome::Accepted { sequence: 0 }
    );
    settle(host, &mut play, &mut episodes);
    let mut clock = PreparedClock::prepare().unwrap();
    let mut prior_frames = 0;
    let turns = std::env::var_os("PETE_PROOF_COMMITTED_TURNS").map(PathBuf::from);
    let mut verified_turns = Vec::with_capacity(2);
    for (sequence, text) in [
        "The hallway label is COPPER KITE.",
        "What was the hallway label?",
        "Remind me of the hallway label in two words.",
    ]
    .iter()
    .enumerate()
    {
        let sequence = sequence as u64;
        let revision = sequence + 1;
        let frame = if let Some(turns) = turns.as_ref().filter(|_| sequence > 0) {
            let frame = committed_turn_frame(turns, sequence, clock.now().unwrap());
            verified_turns.push((
                frame.utterance().content().clone(),
                frame.utterance().sign().get().clone(),
            ));
            frame
        } else {
            frame_with_namespace(
                None,
                &mut clock,
                revision,
                (*text).into(),
                sequence == 0,
                "speech-fixture",
            )
            .unwrap()
        }
        .encode()
        .unwrap();
        assert_eq!(
            play.admit_external_fore("frames", payload, sequence, &frame)
                .unwrap(),
            RemoteIngressOutcome::Accepted { sequence }
        );
        settle(host, &mut play, &mut episodes);
        assert_eq!(episodes.len(), revision as usize);
        let (_, playback) = play
            .playback_reports()
            .next()
            .expect("one admitted speaker");
        let frames = playback.metrics.frames_committed;
        println!("Turn {revision} committed {frames} total playback frames");
        {
            assert!(
                frames > prior_frames,
                "reply {revision} supplied no new PCM before close"
            );
            assert!(episodes.last().unwrap().response().is_some());
        }
        prior_frames = frames;
    }
    for port in ["context", "frames"] {
        play.close_external_fore(port, payload).unwrap();
    }
    assert_eq!(
        settle(host, &mut play, &mut episodes),
        SchedulerStatus::Drained
    );
    assert_eq!(episodes.len(), 3);
    assert_eq!(*episodes[1].episode(), 2);
    if verified_turns.is_empty() {
        assert_eq!(*episodes[1].recalled().get()[0].episode(), 1);
        assert!(episodes[1]
            .response()
            .unwrap()
            .content()
            .to_ascii_lowercase()
            .contains("copper kite"));
    } else {
        assert_eq!(verified_turns.len(), 2);
        for (episode, (content, sign)) in episodes[1..].iter().zip(verified_turns) {
            assert_eq!(episode.observation().content(), &content);
            assert_eq!(episode.observation().identity(), &sign);
            println!(
                "Whisper committed turn reached episode {} with source {}",
                episode.episode(),
                sign
            );
        }
    }
    let reports: Vec<_> = play.playback_reports().collect();
    assert_eq!(reports.len(), 1);
    let (_, playback) = &reports[0];
    assert_eq!(
        playback.lifecycle,
        conduit_std_host::hosted_audio::PlaybackLifecycle::StoppedClosed
    );
    assert!(playback.metrics.frames_committed > 0);
    assert_eq!(playback.metrics.discontinuities, 0);
    assert_eq!(playback.metrics.underruns, 0);
    println!(
        "Pete fixture Plan {} Play {} drained {} frames; PCM sha256 {}",
        plan.plan_id.as_str(),
        play_id.as_str(),
        playback.metrics.frames_committed,
        playback.committed_pcm_sha256,
    );
    host.release_remote_fragment(play).unwrap();
}

fn committed_turn_frame(
    turns: &std::path::Path,
    sequence: u64,
    fixture_observed_at: conduit_time::NativeTemporalInstant,
) -> conduit_pete::PeteCognitionFrame {
    use conduit_plot::rust_binding::NativeRustBinding;
    use sha2::{Digest, Sha256};

    let (file, expected_digest, expected_sign) = match sequence {
        1 => (
            "turn-0.bin",
            "b3fa2de05ba1e815c27f2da07d2d8bd5e775df72aa9f5d8fee93d2279df42f85",
            "4aa191eaecdff519cb00c719f394ba572f508a0ac0dcf7a24fca107e4ebc5207",
        ),
        2 => (
            "turn-1.bin",
            "2b014de39bd2644b056e93afd717311c13c6744db290901244679ad8954e7dff",
            "a342446d1c39fe388b2026411c3f781898f69e523fb737123185316cc4bdabdf",
        ),
        _ => panic!("unexpected committed clip sequence"),
    };
    let bytes = std::fs::read(turns.join(file)).unwrap();
    assert_eq!(format!("{:x}", Sha256::digest(&bytes)), expected_digest);
    let turn = conduit_tongues::CommittedClipTurn::decode(&bytes).unwrap();
    // Recorded clips provide sample positions. This test supplies the anchor
    // that a live capture realization must measure.
    let anchor = conduit_pete::CaptureClockAnchor::new(
        7,
        16_000,
        *turn.first_frame(),
        turn.first_frame() + u64::from(*turn.frame_count()),
        fixture_observed_at,
        0,
    )
    .unwrap();
    let frame = conduit_pete::pete_frame_from_committed_clip(
        &turn,
        &anchor,
        sequence + 1,
        conduit_human::ExperienceTemporalPolicy::new(5_000, 10_000).unwrap(),
        false,
    )
    .unwrap()
    .unwrap();
    assert_eq!(frame.utterance().sign().get(), expected_sign);
    frame
}

pub(super) fn settle(
    host: &mut StdHost,
    play: &mut AdmittedRemoteFragment,
    episodes: &mut Vec<conduit_chat::EpisodeRecord>,
) -> SchedulerStatus {
    settle_with_whisper_dispatch(host, play, episodes).0
}

fn settle_with_whisper_dispatch(
    host: &mut StdHost,
    play: &mut AdmittedRemoteFragment,
    episodes: &mut Vec<conduit_chat::EpisodeRecord>,
) -> (SchedulerStatus, bool) {
    settle_with_generation_mode(host, play, episodes, false)
}

pub(super) fn settle_background(
    host: &mut StdHost,
    play: &mut AdmittedRemoteFragment,
    episodes: &mut Vec<conduit_chat::EpisodeRecord>,
) -> SchedulerStatus {
    settle_with_generation_mode(host, play, episodes, true).0
}

fn settle_with_generation_mode(
    host: &mut StdHost,
    play: &mut AdmittedRemoteFragment,
    episodes: &mut Vec<conduit_chat::EpisodeRecord>,
    background: bool,
) -> (SchedulerStatus, bool) {
    let mut whisper_dispatched = false;
    for _ in 0..12_000 {
        let mut transferred = background && host.poll_fixture_background_generation(play).unwrap();
        if let Some(request) = play.next_host_request() {
            let began_whisper = host
                .begin_fixture_committed_clip_call(play, request)
                .unwrap();
            whisper_dispatched |= began_whisper;
            let handled = began_whisper
                || (background
                    && host
                        .begin_fixture_background_generation(play, request)
                        .unwrap())
                || play.complete_portable_host_call(request).unwrap()
                || (play.playback_reports().next().is_some()
                    && play.complete_fixture_audio_host_call(request).unwrap())
                || host
                    .complete_remote_voice_host_call(play, request, || false)
                    .unwrap();
            assert!(
                handled,
                "unhandled fixture Host Call {}",
                play.host_request_view(request)
                    .unwrap()
                    .contract_id
                    .as_str()
            );
            transferred = true;
        }
        for port in ["episodes", "checkpoints"] {
            while let Some(value) = play
                .take_external_fore(port, ConnectionTrack::Payload)
                .unwrap()
            {
                if port == "episodes" {
                    episodes.push(conduit_chat::EpisodeRecord::decode(&value.bytes).unwrap());
                }
                transferred = true;
            }
        }
        let status = play.step().unwrap_or_else(|error| {
            let failed = play
                .kernel_signs()
                .events()
                .filter(|event| event.kind == conduit_kernel::KernelEventKind::BackFailed)
                .last();
            let placement = failed.and_then(|event| {
                play.kernel_identity()
                    .placements
                    .iter()
                    .find(|(node, _)| *node == event.node)
            });
            panic!(
                "fixture Play {} failed at {placement:?}, Sign {failed:?}: {error}",
                play.identity().active_play_id.as_str()
            );
        });
        if !transferred && !matches!(status, SchedulerStatus::Progress { .. }) {
            return (status, whisper_dispatched);
        }
    }
    panic!("Pete fixture exceeded its bounded step count");
}

pub(super) fn execute_whisper_clips(
    host: &mut StdHost,
    authoring: &conduit_plot::ExpandedAuthoringPlot,
    fragment: &PlanFragment,
) {
    use std::time::{Duration, Instant};

    let context = context(authoring).unwrap();
    let mut play = host.prepare_remote_fragment(fragment).unwrap();
    let track = ConnectionTrack::Payload;
    let value = conduit_chat::encode_body_conversation_context(&context).unwrap();
    assert_eq!(
        play.admit_external_fore("context", track, 0, &value)
            .unwrap(),
        RemoteIngressOutcome::Accepted { sequence: 0 }
    );
    let clips = PathBuf::from(std::env::var_os("PETE_REAL_WHISPER_CLIPS").unwrap());
    let mut episodes = Vec::with_capacity(2);
    let clips = [("addressed-c.pcm", 320), ("addressed-d.pcm", 32_000)]
        .map(|(name, frame)| recorded_clip(&std::fs::read(clips.join(name)).unwrap(), frame));
    assert_eq!(
        play.admit_external_fore("clips", track, 0, &clips[0])
            .unwrap(),
        RemoteIngressOutcome::Accepted { sequence: 0 }
    );
    let (status, dispatched) = settle_with_whisper_dispatch(host, &mut play, &mut episodes);
    assert_ne!(status, SchedulerStatus::Drained);
    assert!(dispatched && episodes.is_empty());
    assert_eq!(
        play.admit_external_fore("clips", track, 1, &clips[1])
            .unwrap(),
        RemoteIngressOutcome::Accepted { sequence: 1 }
    );
    assert_eq!(
        play.admit_external_fore("clips", track, 2, &clips[1])
            .unwrap(),
        RemoteIngressOutcome::Full { sequence: 2 }
    );
    println!("Clip 1 admitted while clip 0 recognition was pending; clip 2 refused at the one-item boundary");
    parallel_plot_fixture::run(host, play.identity().active_play_id.as_str(), "Whisper");
    assert!(episodes.is_empty());

    let mut prior_frames = 0;
    for (sequence, expected_sign) in [
        "4aa191eaecdff519cb00c719f394ba572f508a0ac0dcf7a24fca107e4ebc5207",
        "a342446d1c39fe388b2026411c3f781898f69e523fb737123185316cc4bdabdf",
    ]
    .into_iter()
    .enumerate()
    {
        let deadline = Instant::now() + Duration::from_secs(120);
        loop {
            assert!(Instant::now() < deadline, "speech turn timed out");
            host.poll_fixture_committed_clip_call(&mut play).unwrap();
            assert_ne!(
                settle(host, &mut play, &mut episodes),
                SchedulerStatus::Drained
            );
            let (_, report) = play.playback_reports().next().unwrap();
            if episodes.len() > sequence && report.metrics.frames_committed > prior_frames {
                assert_eq!(episodes[sequence].observation().identity(), expected_sign);
                assert!(episodes[sequence].response().is_some());
                prior_frames = report.metrics.frames_committed;
                println!("Whisper observation {expected_sign} reached episode {} and playback at {prior_frames} frames", sequence + 1);
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    for port in ["context", "clips"] {
        play.close_external_fore(port, track).unwrap();
    }
    assert_eq!(
        settle(host, &mut play, &mut episodes),
        SchedulerStatus::Drained
    );
    assert_eq!(episodes.len(), 2);
    let (_, report) = play.playback_reports().next().unwrap();
    assert_eq!(report.metrics.underruns, 0);
    assert_eq!(report.metrics.discontinuities, 0);
    println!(
        "Whisper, Gemma, Ryan Plan {} Play {} drained {} frames; PCM sha256 {}",
        fragment.plan_id.as_str(),
        play.identity().active_play_id.as_str(),
        report.metrics.frames_committed,
        report.committed_pcm_sha256,
    );
    host.release_remote_fragment(play).unwrap();
}

fn recorded_clip(raw: &[u8], start: u64) -> Vec<u8> {
    use conduit_audio::{
        encode_pcm_clip, PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation,
        MAXIMUM_PCM_FRAMES_PER_BLOCK,
    };
    assert!(raw.len().is_multiple_of(2));
    let block_frames = usize::from(MAXIMUM_PCM_FRAMES_PER_BLOCK);
    let blocks: Vec<_> = raw
        .chunks(block_frames * 2)
        .enumerate()
        .map(|(index, pcm)| {
            PcmFrameHeader::new(
                PcmSampleRepresentation::Signed16LittleEndian,
                16_000,
                PcmChannelLayout::Mono,
                (pcm.len() / 2).try_into().unwrap(),
                7,
                start + (index * block_frames) as u64,
                false,
            )
            .unwrap()
            .encode_frame(pcm)
            .unwrap()
        })
        .collect();
    encode_pcm_clip(&blocks.iter().map(Vec::as_slice).collect::<Vec<_>>()).unwrap()
}

pub(super) fn execute_pcm_stream(
    host: &mut StdHost,
    authoring: &conduit_plot::ExpandedAuthoringPlot,
    fragment: &PlanFragment,
) {
    use std::time::{Duration, Instant};

    let mut play = host.prepare_remote_fragment(fragment).unwrap();
    let track = ConnectionTrack::Payload;
    let body =
        conduit_chat::encode_body_conversation_context(&context(authoring).unwrap()).unwrap();
    assert_eq!(
        play.admit_external_fore("context", track, 0, &body)
            .unwrap(),
        RemoteIngressOutcome::Accepted { sequence: 0 }
    );
    let mut episodes = Vec::with_capacity(2);
    let deadline = Instant::now() + Duration::from_secs(120);
    for (index, frame) in recorded_pcm_frames().into_iter().enumerate() {
        let sequence = index as u64;
        loop {
            assert!(Instant::now() < deadline, "PCM input timed out");
            host.poll_fixture_committed_clip_call(&mut play).unwrap();
            assert_ne!(
                settle(host, &mut play, &mut episodes),
                SchedulerStatus::Drained
            );
            match play
                .admit_external_fore("pcm", track, sequence, &frame)
                .unwrap()
            {
                RemoteIngressOutcome::Accepted { sequence: actual } if actual == sequence => break,
                RemoteIngressOutcome::Full { sequence: actual } if actual == sequence => {
                    std::thread::sleep(Duration::from_millis(1));
                }
                other => panic!("unexpected PCM admission {other:?}"),
            }
        }
    }
    loop {
        assert!(
            Instant::now() < deadline,
            "endpoint or speech reply timed out"
        );
        host.poll_fixture_committed_clip_call(&mut play).unwrap();
        assert_ne!(
            settle(host, &mut play, &mut episodes),
            SchedulerStatus::Drained
        );
        if episodes.len() >= 2
            && play
                .playback_reports()
                .next()
                .unwrap()
                .1
                .metrics
                .frames_committed
                > 0
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(episodes.len(), 2);
    for episode in &episodes {
        assert!(episode.response().is_some());
        println!(
            "Endpoint episode {} heard {:?}, source {}",
            episode.episode(),
            episode.observation().content(),
            episode.observation().identity()
        );
    }
    for port in ["context", "pcm"] {
        play.close_external_fore(port, track).unwrap();
    }
    assert_eq!(
        settle(host, &mut play, &mut episodes),
        SchedulerStatus::Drained
    );
    let (_, report) = play.playback_reports().next().unwrap();
    assert_eq!(report.metrics.underruns, 0);
    assert_eq!(report.metrics.discontinuities, 0);
    println!(
        "Endpoint speech Plan {} Play {} drained {} playback frames",
        fragment.plan_id.as_str(),
        play.identity().active_play_id.as_str(),
        report.metrics.frames_committed,
    );
    host.release_remote_fragment(play).unwrap();
}

pub(super) fn recorded_pcm_frames() -> Vec<Vec<u8>> {
    use conduit_audio::{PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation};
    let clips = PathBuf::from(std::env::var_os("PETE_REAL_WHISPER_CLIPS").unwrap());
    let mut pcm = std::fs::read(clips.join("addressed-c.pcm")).unwrap();
    pcm.extend_from_slice(&[0; 32_000]);
    pcm.extend_from_slice(&std::fs::read(clips.join("addressed-d.pcm")).unwrap());
    pcm.extend_from_slice(&[0; 32_000]);
    assert!(pcm.len().is_multiple_of(2));
    pcm.chunks(640)
        .enumerate()
        .map(|(index, block)| {
            PcmFrameHeader::new(
                PcmSampleRepresentation::Signed16LittleEndian,
                16_000,
                PcmChannelLayout::Mono,
                (block.len() / 2).try_into().unwrap(),
                7,
                index as u64 * 320,
                false,
            )
            .unwrap()
            .encode_frame(block)
            .unwrap()
        })
        .collect()
}
