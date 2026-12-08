//! Run the sealed speech return Cord without a network or installed Body.
use super::super::spoken_execution_fixture::{recorded_pcm_frames, settle};
use super::super::*;
use conduit_core::Plan;
use conduit_kernel::{
    scheduler::{RemoteIngressOutcome, SchedulerStatus},
    RemoteEndpointId,
};
use conduit_std_host::remote_cord_sessions::activate_in_process;
use conduit_std_host::AdmittedRemoteFragment;
use std::time::{Duration, Instant};

pub(super) fn run(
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
    // Reserve bounded trace capacity before either Play starts. The route
    // still admits one audio block at a time.
    let retention = conduit_std_host::RemoteSignRetention {
        event_items: 8_192,
        remote_items: 4_096,
    };
    let mut source = compute
        .prepare_fixture_remote_fragment(fragment_for(compute), retention)
        .unwrap();
    let mut sink = speaker
        .prepare_fixture_remote_fragment(fragment_for(speaker), retention)
        .unwrap();
    assert_ne!(source.identity().host_id, sink.identity().host_id);
    assert_eq!(source.sessions().len(), 1);
    assert_eq!(sink.sessions().len(), 1);
    let egress = source.sessions().iter().next().unwrap().endpoint;
    let ingress = sink.sessions().iter().next().unwrap().endpoint;
    activate_in_process(
        source.sessions_mut().get_mut(egress).unwrap(),
        sink.sessions_mut().get_mut(ingress).unwrap(),
    )
    .unwrap();

    let track = ConnectionTrack::Payload;
    let context = context(authoring).unwrap();
    let encoded = conduit_chat::encode_body_conversation_context(&context).unwrap();
    assert_eq!(
        source
            .admit_external_fore("context", track, 0, &encoded)
            .unwrap(),
        RemoteIngressOutcome::Accepted { sequence: 0 }
    );
    let mut episodes = Vec::with_capacity(2);
    let mut returned = 0;
    let mut pump = |source: &mut AdmittedRemoteFragment, sink: &mut AdmittedRemoteFragment| {
        compute.poll_fixture_committed_clip_call(source).unwrap();
        let status = settle(compute, source, &mut episodes);
        if return_audio(source, sink, egress, ingress, returned) {
            returned += 1;
        }
        (status, step_speaker(sink), episodes.len(), returned)
    };
    let deadline = Instant::now() + Duration::from_secs(120);
    for (index, frame) in recorded_pcm_frames().into_iter().enumerate() {
        let sequence = index as u64;
        loop {
            assert!(Instant::now() < deadline, "split PCM input timed out");
            let (status, _, _, _) = pump(&mut source, &mut sink);
            assert_ne!(status, SchedulerStatus::Drained);
            match source
                .admit_external_fore("pcm", track, sequence, &frame)
                .unwrap()
            {
                RemoteIngressOutcome::Accepted { sequence: actual } if actual == sequence => break,
                RemoteIngressOutcome::Full { sequence: actual } if actual == sequence => {
                    std::thread::sleep(Duration::from_millis(1));
                }
                other => panic!("unexpected split PCM input {other:?}"),
            }
        }
    }
    loop {
        assert!(Instant::now() < deadline, "split speech reply timed out");
        let (_, _, count, sent) = pump(&mut source, &mut sink);
        if count == 2
            && sent > 0
            && sink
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
    for port in ["context", "pcm"] {
        source.close_external_fore(port, track).unwrap();
    }
    let mut closed = false;
    loop {
        assert!(Instant::now() < deadline, "split speech Play did not drain");
        let (source_status, sink_status, _, _) = pump(&mut source, &mut sink);
        if !closed && source.egress_terminal(egress).unwrap() {
            sink.close_ingress(ingress).unwrap();
            closed = true;
        }
        if closed
            && source_status == SchedulerStatus::Drained
            && sink_status == SchedulerStatus::Drained
        {
            break;
        }
    }
    assert_eq!(episodes.len(), 2);
    assert!(episodes.iter().all(|episode| episode.response().is_some()));
    let (_, audio) = sink.playback_reports().next().unwrap();
    assert_eq!(audio.metrics.frames_committed, 57_400);
    assert_eq!(audio.metrics.underruns, 0);
    assert_eq!(audio.metrics.discontinuities, 0);
    println!(
        "Split Plan {} source Play {} speaker Play {} delivered {returned} PCM blocks and {} playback frames",
        plan.plan_id.as_str(),
        source.identity().active_play_id.as_str(),
        sink.identity().active_play_id.as_str(),
        audio.metrics.frames_committed
    );
    compute.release_remote_fragment(source).unwrap();
    speaker.release_remote_fragment(sink).unwrap();
}

fn step_speaker(play: &mut AdmittedRemoteFragment) -> SchedulerStatus {
    for _ in 0..64 {
        if let Some(request) = play.next_host_request() {
            assert!(
                play.complete_portable_host_call(request).unwrap()
                    || play.complete_fixture_audio_host_call(request).unwrap()
            );
        }
        let status = play.step().unwrap();
        if !matches!(status, SchedulerStatus::Progress { .. }) {
            return status;
        }
    }
    panic!("speaker exceeded bounded fixture step count");
}

fn return_audio(
    source: &mut AdmittedRemoteFragment,
    sink: &mut AdmittedRemoteFragment,
    egress: RemoteEndpointId,
    ingress: RemoteEndpointId,
    expected_sequence: u64,
) -> bool {
    let Some(value) = source.next_egress(egress).unwrap() else {
        return false;
    };
    assert_eq!(value.sequence, expected_sequence);
    assert!(value.bytes.len() <= conduit_std_offers::RYAN_PCM_BLOCK_BYTES as usize);
    match sink
        .admit_ingress(ingress, value.sequence, &value.bytes)
        .unwrap()
    {
        RemoteIngressOutcome::Accepted { sequence } if sequence == value.sequence => {
            source.accept_egress(&value).unwrap();
            source.deliver_egress(&value).unwrap();
            true
        }
        RemoteIngressOutcome::Full { sequence } if sequence == value.sequence => false,
        other => panic!("unexpected PCM return admission {other:?}"),
    }
}
