//! Exercise the standing microphone Back using a paced replay process.
use super::super::super::spoken_execution_fixture::{parallel_plot_fixture, settle_background};
use super::*;
use conduit_kernel::{KernelEventKind, NodeId, RequestId};

pub(crate) fn run(
    compute: &mut StdHost,
    speaker: &mut StdHost,
    authoring: &conduit_plot::ExpandedAuthoringPlot,
    plan: &Plan,
) {
    let fragment_for = |host: &StdHost| {
        plan.fragments
            .iter()
            .find(|part| part.host_id == host.advertisement().host_id)
            .unwrap()
    };
    let retention = conduit_std_host::RemoteSignRetention {
        event_items: 8_192,
        remote_items: 4_096,
    };
    let mut source = compute
        .prepare_fixture_remote_fragment(fragment_for(compute), retention)
        .unwrap();
    let mut robot = speaker
        .prepare_fixture_remote_fragment(fragment_for(speaker), retention)
        .unwrap();
    let reply_out = endpoint(&source, RemoteCordDirection::Egress);
    let reply_in = endpoint(&robot, RemoteCordDirection::Ingress);
    let pcm_out = endpoint(&robot, RemoteCordDirection::Egress);
    let pcm_in = endpoint(&source, RemoteCordDirection::Ingress);
    let mut replies = connect(&mut source, reply_out, &mut robot, reply_in);
    let mut uplink = connect(&mut robot, pcm_out, &mut source, pcm_in);

    let node_for = |part: &AdmittedRemoteFragment, host: &StdHost, kind: &str| {
        let gear = fragment_for(host)
            .placements
            .iter()
            .find(|gear| gear.kind_id.as_str() == kind)
            .unwrap();
        part.kernel_identity()
            .node_for_placement(&gear.placement_id)
            .unwrap()
    };
    let model_node = node_for(&source, compute, conduit_ai::LLM_GENERATE_FLOW_KIND);
    let recognizer_node = node_for(
        &source,
        compute,
        conduit_tongues::SPEECH_RECOGNIZE_COMMITTED_CLIPS_KIND,
    );
    let voice_node = node_for(
        &source,
        compute,
        conduit_tongues::SPEECH_SYNTHESIZE_REPLY_EVENTS_KIND,
    );
    let capture_node = node_for(
        &robot,
        speaker,
        conduit_semantic_catalog::MICROPHONE_STANDING_PCM_SOURCE_KIND,
    );

    let track = ConnectionTrack::Payload;
    let conversation =
        conduit_chat::encode_body_conversation_context(&context(authoring).unwrap()).unwrap();
    assert_eq!(
        source
            .admit_external_fore("context", track, 0, &conversation)
            .unwrap(),
        RemoteIngressOutcome::Accepted { sequence: 0 }
    );
    assert_eq!(
        robot
            .admit_external_fore("request", track, 0, b"capture")
            .unwrap(),
        RemoteIngressOutcome::Accepted { sequence: 0 }
    );

    let mut episodes = Vec::with_capacity(2);
    let mut parallel_observed = false;
    let mut pcm_blocks = 0;
    let mut blocks = 0;
    let mut before_second_reply = 0;
    let started = Instant::now();
    let deadline = started + Duration::from_secs(120);
    let mut next_report = started + Duration::from_secs(5);
    let mut reported_episodes = 0;
    let mut longest_turn = Duration::ZERO;
    let mut last_turn = Instant::now();
    let mut transfer_capture =
        |compute: &mut StdHost,
         robot: &mut AdmittedRemoteFragment,
         source: &mut AdmittedRemoteFragment,
         episodes: &mut Vec<conduit_chat::EpisodeRecord>| {
            if transfer_pcm(
                &mut uplink,
                robot,
                source,
                pcm_out,
                pcm_in,
                pcm_blocks,
                conduit_std_offers::MICROPHONE_PCM_BLOCK_BYTES,
                |play| {
                    if Instant::now() >= deadline {
                        return false;
                    }
                    compute.poll_fixture_committed_clip_call(play).unwrap();
                    settle_background(compute, play, episodes);
                    true
                },
            ) {
                pcm_blocks += 1;
            }
        };
    let (frames, clips) = loop {
        let clips =
            last_completion(&source, recognizer_node).map_or(0, |request| u64::from(request.0) + 1);
        if episodes.len() < 2 {
            before_second_reply = blocks;
        }
        let now = Instant::now();
        longest_turn = longest_turn.max(now - last_turn);
        last_turn = now;
        if now >= next_report {
            let (_, report) = robot.playback_reports().next().unwrap();
            println!(
                "Standing replay {:?}: {clips} clips, {} episodes, {blocks} reply events, {} frames, model pending {:?}, capture completed {:?}",
                now - started, episodes.len(), report.metrics.frames_committed,
                pending_call(&source, model_node), last_completion(&robot, capture_node),
            );
            next_report = now + Duration::from_secs(5);
        }
        assert!(now < deadline, "standing replay did not finish");
        step_capture(speaker, &mut robot);
        compute
            .poll_fixture_committed_clip_call(&mut source)
            .unwrap();
        let source_status = settle_background(compute, &mut source, &mut episodes);
        if !parallel_observed {
            if let Some(request) = pending_call(&source, model_node) {
                assert!(episodes.is_empty());
                let capture_before = last_completion(&robot, capture_node);
                parallel_plot_fixture::run(
                    compute,
                    source.identity().active_play_id.as_str(),
                    "Gemma generation",
                );
                assert_eq!(pending_call(&source, model_node), Some(request));
                let window = Instant::now() + Duration::from_millis(250);
                while last_completion(&robot, capture_node) == capture_before {
                    assert!(
                        Instant::now() < window,
                        "capture did not advance alongside the pending model call"
                    );
                    step_capture(speaker, &mut robot);
                    transfer_capture(compute, &mut robot, &mut source, &mut episodes);
                    std::thread::sleep(Duration::from_millis(1));
                }
                assert_eq!(pending_call(&source, model_node), Some(request));
                assert!(episodes.is_empty());
                println!(
                    "Standing microphone Play {} advanced from request {capture_before:?} to {:?} while model node {:?} request {:?} remained pending",
                    robot.identity().active_play_id.as_str(),
                    last_completion(&robot, capture_node), model_node, request,
                );
                parallel_observed = true;
            }
        }
        transfer_capture(compute, &mut robot, &mut source, &mut episodes);
        let delivered_reply = transfer_pcm(
            &mut replies,
            &mut source,
            &mut robot,
            reply_out,
            reply_in,
            blocks,
            conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_INPUT_BYTES,
            |play| {
                if Instant::now() >= deadline {
                    return false;
                }
                step_capture(speaker, play);
                true
            },
        );
        if delivered_reply {
            blocks += 1;
        }
        for episode in &episodes[reported_episodes..] {
            println!(
                "Gemma episode {} produced response: {}",
                reported_episodes + 1,
                episode.response().is_some()
            );
            reported_episodes += 1;
        }
        let (_, playback) = robot.playback_reports().next().unwrap();
        if episodes.len() == 2
            && clips == 2
            && blocks > before_second_reply
            && !delivered_reply
            && source_status == SchedulerStatus::Idle
            && pending_call(&source, model_node).is_none()
            && pending_call(&source, voice_node).is_none()
        {
            assert!(episodes.iter().all(|episode| episode.response().is_some()));
            assert_eq!(playback.metrics.underruns, 0);
            assert_eq!(playback.metrics.discontinuities, 0);
            assert!(playback.metrics.frames_committed > 0);
            break (playback.metrics.frames_committed, clips);
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    assert!(
        parallel_observed,
        "independent Plot did not overlap generation"
    );
    assert!(
        longest_turn < Duration::from_secs(2),
        "shared fixture turn exceeded the capture deadline: {longest_turn:?}"
    );
    let pid_path = PathBuf::from(std::env::var_os("PETE_REPLAY_PROCESS_ID_PATH").unwrap());
    let pid: u32 = std::fs::read_to_string(pid_path)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let process = PathBuf::from(format!("/proc/{pid}"));
    assert!(process.exists(), "standing replay should still be running");
    robot.cancel().unwrap();
    source.cancel().unwrap();
    assert_eq!(robot.step().unwrap(), SchedulerStatus::Cancelled);
    assert_eq!(source.step().unwrap(), SchedulerStatus::Cancelled);
    assert!(!process.exists(), "cancel must reap the replay provider");
    println!(
        "Standing replay Plan {} carried {pcm_blocks} PCM blocks for {clips} clips and {blocks} acknowledged reply events, committed {frames} playback frames and reaped its PCM provider on cancellation; longest fixture pump interval {longest_turn:?}",
        plan.plan_id.as_str()
    );
    speaker.release_remote_fragment(robot).unwrap();
    compute.release_remote_fragment(source).unwrap();
}

fn pending_call(play: &AdmittedRemoteFragment, node: NodeId) -> Option<RequestId> {
    let event = play
        .kernel_signs()
        .events()
        .filter(|event| {
            event.node == node
                && matches!(
                    event.kind,
                    KernelEventKind::HostCallRequested | KernelEventKind::HostCallCompleted
                )
        })
        .last()?;
    (event.kind == KernelEventKind::HostCallRequested)
        .then_some(event.request)
        .flatten()
}

fn last_completion(play: &AdmittedRemoteFragment, node: NodeId) -> Option<RequestId> {
    play.kernel_signs()
        .events()
        .filter(|event| event.node == node && event.kind == KernelEventKind::HostCallCompleted)
        .last()
        .and_then(|event| event.request)
}

fn step_capture(host: &mut StdHost, play: &mut AdmittedRemoteFragment) {
    for _ in 0..64 {
        let progressed = play.poll_fixture_microphone_pcm().unwrap();
        let worked = if let Some(request) = play.next_host_request() {
            assert!(
                play.complete_portable_host_call(request).unwrap()
                    || play.complete_fixture_audio_host_call(request).unwrap()
                    || host
                        .complete_remote_microphone_host_call(play, request, || false)
                        .unwrap()
            );
            true
        } else {
            false
        };
        let status = play.step().unwrap();
        assert!(!matches!(
            status,
            SchedulerStatus::Cancelled | SchedulerStatus::Drained
        ));
        if !progressed && !worked && !matches!(status, SchedulerStatus::Progress { .. }) {
            return;
        }
    }
    // A backlog can keep the capture ready. Yield after this bounded turn.
}
