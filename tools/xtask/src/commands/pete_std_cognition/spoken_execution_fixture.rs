//! End-to-end proof through one standalone fragment and an in-process PCM sink.
use super::*;
use conduit_kernel::scheduler::{RemoteIngressOutcome, SchedulerStatus};
use conduit_std_host::AdmittedRemoteFragment;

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
    let transcripts = std::env::var_os("PETE_PROOF_VERIFIED_TRANSCRIPTS").map(PathBuf::from);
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
        let frame = if let Some(transcripts) = transcripts.as_ref().filter(|_| sequence > 0) {
            let frame = verified_transcript_frame(transcripts, sequence, clock.now().unwrap());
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
        assert_eq!(
            play.admit_external_fore("reflections", payload, sequence, &revision.to_le_bytes())
                .unwrap(),
            RemoteIngressOutcome::Accepted { sequence }
        );
        settle(host, &mut play, &mut episodes);
        let (_, playback) = play
            .playback_reports()
            .next()
            .expect("one admitted speaker");
        let frames = playback.metrics.frames_committed;
        println!("Turn {revision} committed {frames} total playback frames");
        if revision > 1 {
            assert!(
                frames > prior_frames,
                "reply {revision} supplied no new PCM before close"
            );
            assert!(episodes.last().unwrap().response().is_some());
        }
        prior_frames = frames;
    }
    for port in ["context", "frames", "reflections"] {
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
        assert!(
            episodes[1]
                .response()
                .unwrap()
                .content()
                .to_ascii_lowercase()
                .contains("copper kite")
        );
    } else {
        assert_eq!(verified_turns.len(), 2);
        for (episode, (content, sign)) in episodes[1..].iter().zip(verified_turns) {
            assert_eq!(episode.observation().content(), &content);
            assert_eq!(episode.observation().identity(), &sign);
            println!(
                "Verified transcript reached episode {} with source {}",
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

fn verified_transcript_frame(
    transcripts: &std::path::Path,
    sequence: u64,
    fixture_observed_at: conduit_time::NativeTemporalInstant,
) -> conduit_pete::PeteCognitionFrame {
    use sha2::{Digest, Sha256};
    let (file, expected_hash) = match sequence {
        1 => (
            "c.txt",
            "0fc3eb2a5c68768b05799c472106ab4e547d34134db78d6309f6b1fd9c0d2d31",
        ),
        2 => (
            "d.txt",
            "7e74ada0f1cd64e2ae7572986cb2d46db189211cec9be1cabdb62f942107eca7",
        ),
        _ => panic!("unexpected verified transcript sequence"),
    };
    let transcript = std::fs::read_to_string(transcripts.join(file)).unwrap();
    let text = transcript.trim();
    assert_eq!(
        format!("{:x}", Sha256::digest(text.as_bytes())),
        expected_hash
    );
    let message = conduit_tongues::CommittedUserMessage {
        role: "user".into(),
        source: "committed-external-speech".into(),
        turn_identity: format!("fixture/whisper/{expected_hash}"),
        text: text.into(),
    };
    let speech =
        conduit_pete::pete_addressed_speech_utterance(&message, fixture_observed_at.clone(), false)
            .unwrap()
            .unwrap();
    conduit_pete::PeteCognitionFrame::new(
        conduit_pete::PeteCognitionBatteryInput::Missing,
        None,
        speech.turn_identity,
        fixture_observed_at,
        sequence + 1,
        conduit_human::ExperienceTemporalPolicy::new(5_000, 10_000).unwrap(),
        speech.utterance,
    )
    .unwrap()
}

fn settle(
    host: &mut StdHost,
    play: &mut AdmittedRemoteFragment,
    episodes: &mut Vec<conduit_chat::EpisodeRecord>,
) -> SchedulerStatus {
    for _ in 0..12_000 {
        let mut transferred = false;
        if let Some(request) = play.next_host_request() {
            let handled = play.complete_portable_host_call(request).unwrap()
                || play.complete_fixture_audio_host_call(request).unwrap()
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
        for port in ["reactions", "attention", "episodes", "checkpoints"] {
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
        let status = play.step().unwrap();
        if !transferred && !matches!(status, SchedulerStatus::Progress { .. }) {
            return status;
        }
    }
    panic!("Pete fixture exceeded its bounded step count");
}
