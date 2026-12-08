//! Run both sealed PCM Cords across fixture loopback TCP sessions.
use super::super::spoken_execution_fixture::{recorded_pcm_frames, settle};
use super::super::*;
use conduit_core::Plan;
use conduit_kernel::{
    scheduler::{RemoteIngressOutcome, SchedulerStatus},
    RemoteEndpointId,
};
use conduit_plan_lowering::lowering::RemoteCordDirection;
use conduit_wire::SessionMessage;

#[path = "split_speech_wire.rs"]
mod wire;
use conduit_std_host::{AdmittedRemoteFragment, InstalledRemoteFragment};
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
    assert_eq!(source.sessions().len(), 2);
    assert_eq!(sink.sessions().len(), 2);
    let egress = endpoint(&source, RemoteCordDirection::Egress);
    let ingress = endpoint(&sink, RemoteCordDirection::Ingress);
    let capture_egress = endpoint(&sink, RemoteCordDirection::Egress);
    let capture_ingress = endpoint(&source, RemoteCordDirection::Ingress);
    let mut wire = connect(&mut source, egress, &mut sink, ingress);
    let mut capture_wire = connect(&mut sink, capture_egress, &mut source, capture_ingress);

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
    let mut pump = |wire: &mut wire::FixtureLink,
                    source: &mut AdmittedRemoteFragment,
                    sink: &mut AdmittedRemoteFragment| {
        compute.poll_fixture_committed_clip_call(source).unwrap();
        let status = settle(compute, source, &mut episodes);
        if transfer_pcm(
            wire,
            source,
            sink,
            egress,
            ingress,
            returned,
            conduit_std_offers::RYAN_PCM_BLOCK_BYTES,
            |play| {
                step_speaker(play);
            },
        ) {
            returned += 1;
        }
        (status, step_speaker(sink), episodes.len(), returned)
    };
    let deadline = Instant::now() + Duration::from_secs(120);
    let mut captured = 0;
    for frame in recorded_pcm_frames() {
        assert!(Instant::now() < deadline, "split PCM input timed out");
        let (status, _, _, _) = pump(&mut wire, &mut source, &mut sink);
        assert_ne!(status, SchedulerStatus::Drained);
        assert_eq!(
            sink.admit_external_fore("pcm", track, captured, &frame)
                .unwrap(),
            RemoteIngressOutcome::Accepted { sequence: captured },
        );
        step_speaker(&mut sink);
        assert!(transfer_pcm(
            &mut capture_wire,
            &mut sink,
            &mut source,
            capture_egress,
            capture_ingress,
            captured,
            conduit_std_offers::MICROPHONE_PCM_BLOCK_BYTES,
            step_endpoint,
        ));
        captured += 1;
    }
    assert_eq!(captured, 241);
    loop {
        assert!(Instant::now() < deadline, "split speech reply timed out");
        let (_, _, count, sent) = pump(&mut wire, &mut source, &mut sink);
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
    sink.close_external_fore("pcm", track).unwrap();
    step_speaker(&mut sink);
    assert!(sink.egress_terminal(capture_egress).unwrap());
    close_cord(
        &mut capture_wire,
        &mut sink,
        capture_egress,
        &mut source,
        capture_ingress,
        captured,
    );
    source.close_external_fore("context", track).unwrap();
    let mut closed = false;
    loop {
        assert!(Instant::now() < deadline, "split speech Play did not drain");
        let (source_status, sink_status, _, sequence) = pump(&mut wire, &mut source, &mut sink);
        if !closed && source.egress_terminal(egress).unwrap() {
            close_cord(&mut wire, &mut source, egress, &mut sink, ingress, sequence);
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
        "Split Plan {} source Play {} speaker Play {} acknowledged consumption of {captured} capture blocks and {returned} reply blocks over loopback TCP and {} playback frames",
        plan.plan_id.as_str(),
        source.identity().active_play_id.as_str(),
        sink.identity().active_play_id.as_str(),
        audio.metrics.frames_committed
    );
    compute.release_remote_fragment(source).unwrap();
    speaker.release_remote_fragment(sink).unwrap();
}

fn endpoint(play: &AdmittedRemoteFragment, direction: RemoteCordDirection) -> RemoteEndpointId {
    play.sessions()
        .iter()
        .find(|session| session.direction == direction)
        .unwrap()
        .endpoint
}

fn connect(
    sender: &mut AdmittedRemoteFragment,
    egress: RemoteEndpointId,
    receiver: &mut AdmittedRemoteFragment,
    ingress: RemoteEndpointId,
) -> wire::FixtureLink {
    let mut wire = wire::FixtureLink::connect_loopback();
    wire.forward(sender, egress, receiver, ingress, None);
    wire.reverse(receiver, ingress, sender, egress, None);
    wire.forward(
        sender,
        egress,
        receiver,
        ingress,
        Some(SessionMessage::Ready),
    );
    wire.reverse(
        receiver,
        ingress,
        sender,
        egress,
        Some(SessionMessage::Ready),
    );
    wire
}

fn close_cord(
    wire: &mut wire::FixtureLink,
    sender: &mut AdmittedRemoteFragment,
    egress: RemoteEndpointId,
    receiver: &mut AdmittedRemoteFragment,
    ingress: RemoteEndpointId,
    final_sequence: u64,
) {
    let terminal = SessionMessage::InputClosed { final_sequence };
    assert_eq!(
        wire.forward(sender, egress, receiver, ingress, Some(terminal)),
        terminal
    );
    receiver.close_ingress(ingress).unwrap();
}

fn step_endpoint(play: &mut InstalledRemoteFragment) {
    for _ in 0..64 {
        if !matches!(play.step().unwrap(), SchedulerStatus::Progress { .. }) {
            return;
        }
    }
    panic!("endpoint exceeded bounded fixture step count");
}

fn step_speaker(play: &mut InstalledRemoteFragment) -> SchedulerStatus {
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

fn transfer_pcm(
    wire: &mut wire::FixtureLink,
    source: &mut AdmittedRemoteFragment,
    sink: &mut AdmittedRemoteFragment,
    egress: RemoteEndpointId,
    ingress: RemoteEndpointId,
    expected_sequence: u64,
    bound: u32,
    advance: impl FnOnce(&mut InstalledRemoteFragment),
) -> bool {
    let Some(value) = source.next_egress(egress).unwrap() else {
        return false;
    };
    assert_eq!(value.sequence, expected_sequence);
    assert!(value.bytes.len() <= bound as usize);
    let offered = SessionMessage::Offered {
        sequence: value.sequence,
        payload: &value.bytes,
    };
    let SessionMessage::Offered { sequence, payload } =
        wire.forward(source, egress, sink, ingress, Some(offered))
    else {
        panic!("expected encoded PCM offer");
    };
    match sink.admit_ingress(ingress, sequence, payload).unwrap() {
        RemoteIngressOutcome::Accepted { sequence } if sequence == value.sequence => {
            let accepted = SessionMessage::Accepted { sequence };
            assert_eq!(
                wire.reverse(sink, ingress, source, egress, Some(accepted)),
                accepted
            );
            source.accept_egress(&value).unwrap();
            assert!(
                sink.observe_fixture_ingress_delivery(ingress, sequence, advance)
                    .unwrap(),
                "receiver must consume this PCM block before delivery acknowledgement"
            );
            let delivered = SessionMessage::Delivered { sequence };
            assert_eq!(
                wire.reverse(sink, ingress, source, egress, Some(delivered)),
                delivered
            );
            source.deliver_egress(&value).unwrap();
            true
        }
        RemoteIngressOutcome::Full { sequence } if sequence == value.sequence => {
            let pressure = SessionMessage::Pressure { sequence };
            assert_eq!(
                wire.reverse(sink, ingress, source, egress, Some(pressure)),
                pressure
            );
            false
        }
        other => panic!("unexpected PCM admission {other:?}"),
    }
}
