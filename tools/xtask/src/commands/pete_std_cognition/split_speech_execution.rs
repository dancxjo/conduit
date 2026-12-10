//! Run both sealed PCM Cords across fixture loopback TCP sessions.
use super::super::spoken_execution_fixture::{recorded_pcm_frames, settle};
use super::super::*;
use conduit_audio::{PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation};
use conduit_core::Plan;
use conduit_kernel::{
    scheduler::{RemoteIngressOutcome, SchedulerStatus},
    KernelEventKind, RemoteEndpointId, SignQuery,
};
use conduit_plan_lowering::lowering::RemoteCordDirection;
use conduit_wire::SessionMessage;

#[path = "split_speech_wire.rs"]
mod wire;
use conduit_std_host::{AdmittedRemoteFragment, InstalledRemoteFragment};
#[path = "standing_speech_replay.rs"]
pub(super) mod standing;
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
    let source_sign_capacity = source.kernel_signs().allocation_capacity();
    let sink_sign_capacity = sink.kernel_signs().allocation_capacity();
    assert_ne!(source.identity().host_id, sink.identity().host_id);
    assert_eq!(source.sessions().len(), 2);
    assert_eq!(sink.sessions().len(), 2);
    if std::env::var_os("PETE_REPLAY_PLACEMENTS_ONLY").is_some() {
        for (host, admitted) in [(&*compute, &source), (&*speaker, &sink)] {
            for (node, id) in &admitted.kernel_identity().placements {
                let placement = fragment_for(host)
                    .placements
                    .iter()
                    .find(|placement| &placement.placement_id == id)
                    .expect("lowered placement belongs to the selected fragment");
                println!(
                    "{} node={} placement={} gear={} kind={} Back={}",
                    admitted.identity().host_id.as_str(),
                    node.0,
                    id.as_str(),
                    placement.gear_id.as_str(),
                    placement.kind_id.as_str(),
                    placement.implementation_id.as_str()
                );
            }
        }
        speaker.release_remote_fragment(sink).unwrap();
        compute.release_remote_fragment(source).unwrap();
        return;
    }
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
    let mut episodes = Vec::with_capacity(3);
    let mut returned = 0;
    let deadline = Instant::now() + Duration::from_secs(250);
    let mut pump = |compute: &mut StdHost,
                    episodes: &mut Vec<conduit_chat::EpisodeRecord>,
                    wire: &mut wire::FixtureLink,
                    source: &mut AdmittedRemoteFragment,
                    sink: &mut AdmittedRemoteFragment| {
        compute.poll_fixture_committed_clip_call(source).unwrap();
        let status = settle(compute, source, episodes);
        if transfer_pcm(
            wire,
            source,
            sink,
            egress,
            ingress,
            returned,
            conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_INPUT_BYTES,
            |play| {
                if Instant::now() >= deadline {
                    return false;
                }
                step_speaker(play);
                true
            },
        ) {
            returned += 1;
        }
        (status, step_speaker(sink), episodes.len(), returned)
    };
    let mut clips = 0;
    let mut captured = 0;
    let voiced_input = recorded_pcm_frames();
    let voiced_blocks = voiced_input.len() as u64;
    assert_eq!(voiced_blocks, 241);
    // Follow the capture sample clock. After a slow scheduler turn the
    // feeder delays later blocks instead of catching up in bursts.
    let pcm_frames_per_block = u64::from(conduit_std_offers::MICROPHONE_PCM_BLOCK_FRAMES);
    let sample_rate_hz = 16_000;
    let period =
        Duration::from_nanos(pcm_frames_per_block * 1_000_000_000 / u64::from(sample_rate_hz));
    let quiet_blocks = 180 * u64::from(sample_rate_hz) / pcm_frames_per_block;
    assert_eq!(period * quiet_blocks as u32, Duration::from_secs(180));
    let quiet_start = voiced_input
        .last()
        .map(|frame| {
            let (header, _) = PcmFrameHeader::decode_frame(frame).unwrap();
            header.start_frame() + u64::from(header.frame_count())
        })
        .unwrap();
    let silence = [0; conduit_std_offers::MICROPHONE_PCM_BLOCK_FRAMES as usize * 2];
    let quiet_input = (0..quiet_blocks).map(|index| {
        PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            sample_rate_hz,
            PcmChannelLayout::Mono,
            conduit_std_offers::MICROPHONE_PCM_BLOCK_FRAMES,
            7,
            quiet_start + index * pcm_frames_per_block,
            false,
        )
        .unwrap()
        .encode_frame(&silence)
        .unwrap()
    });
    let recovery_start = quiet_start + quiet_blocks * pcm_frames_per_block;
    let clips_root = PathBuf::from(std::env::var_os("PETE_REAL_WHISPER_CLIPS").unwrap());
    let mut recovery_pcm = std::fs::read(clips_root.join("addressed-d.pcm")).unwrap();
    recovery_pcm.extend_from_slice(&[0; 32_000]);
    let recovery_blocks = recovery_pcm.len().div_ceil(silence.len()) as u64;
    let recovery_input = recovery_pcm
        .chunks(silence.len())
        .enumerate()
        .map(|(index, pcm)| {
            PcmFrameHeader::new(
                PcmSampleRepresentation::Signed16LittleEndian,
                sample_rate_hz,
                PcmChannelLayout::Mono,
                (pcm.len() / 2).try_into().unwrap(),
                7,
                recovery_start + index as u64 * pcm_frames_per_block,
                false,
            )
            .unwrap()
            .encode_frame(pcm)
            .unwrap()
        });
    let mut quiet_wall_start = None;
    let mut pre_recovery_frames = None;
    let mut last_quiet_admission = None;
    let mut longest_gap = Duration::ZERO;
    let mut replies_during_quiet = 0;
    let quiet_end = voiced_blocks + quiet_blocks;
    for frame in voiced_input
        .into_iter()
        .chain(quiet_input)
        .chain(recovery_input)
    {
        if captured == voiced_blocks {
            assert_eq!(clips, 2);
            quiet_wall_start = Some(Instant::now());
        }
        if captured == quiet_end {
            assert_eq!(clips, 2, "quiet input must produce no additional clips");
            assert_eq!(episodes.len(), 2);
            let quiet_wall = quiet_wall_start.take().unwrap().elapsed();
            assert!(quiet_wall >= period * quiet_blocks as u32);
            let gap = sink
                .kernel_signs()
                .retention_gap()
                .expect("quiet input must cross the trace horizon before speech returns");
            let (_, audio) = sink.playback_reports().next().unwrap();
            let frames = audio.metrics.frames_committed;
            assert!(frames > 0);
            assert_eq!(
                audio.last_reply_completion,
                Some(conduit_audio::ReplyPlaybackCompletion::Drained { reply: 1 })
            );
            pre_recovery_frames = Some(frames);
            println!(
                "Before third utterance: {quiet_blocks} quiet blocks in {quiet_wall:?} wall time, longest interval {longest_gap:?}, zero new clips, {replies_during_quiet} reply events, {} evicted trace events",
                gap.entries,
            );
        }
        assert!(Instant::now() < deadline, "split PCM input timed out");
        let (status, _, _, sent) = pump(compute, &mut episodes, &mut wire, &mut source, &mut sink);
        assert_ne!(status, SchedulerStatus::Drained);
        if let Some(quiet_start) = quiet_wall_start {
            let previous = last_quiet_admission.unwrap_or(quiet_start);
            let due = previous + period;
            while let Some(remaining) = due.checked_duration_since(Instant::now()) {
                std::thread::sleep(remaining);
            }
            let admission = Instant::now();
            longest_gap = longest_gap.max(admission - previous);
            last_quiet_admission = Some(admission);
            replies_during_quiet = sent;
        }
        assert_eq!(
            sink.admit_rolling_local_pcm_fore("pcm", captured, &frame)
                .unwrap(),
            RemoteIngressOutcome::Accepted { sequence: captured },
        );
        step_speaker(&mut sink);
        // Release settled local observation history before more work needs
        // event Sign capacity. The checked kernel refuses unsettled inputs.
        assert_eq!(sink.retire_settled_local_pcm_fore("pcm").unwrap(), 1);
        if transfer_pcm(
            &mut capture_wire,
            &mut sink,
            &mut source,
            capture_egress,
            capture_ingress,
            clips,
            conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32,
            |play| {
                if Instant::now() >= deadline {
                    return false;
                }
                compute.poll_fixture_committed_clip_call(play).unwrap();
                settle(compute, play, &mut episodes);
                std::thread::sleep(Duration::from_millis(1));
                true
            },
        ) {
            clips += 1;
        }
        captured += 1;
    }
    assert_eq!(captured, quiet_end + recovery_blocks);
    assert_eq!(clips, 3);
    loop {
        assert!(Instant::now() < deadline, "split speech reply timed out");
        let (_, _, count, sent) = pump(compute, &mut episodes, &mut wire, &mut source, &mut sink);
        if count == 3
            && sent > replies_during_quiet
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
    sink.close_rolling_local_pcm_fore("pcm").unwrap();
    step_speaker(&mut sink);
    assert!(sink.egress_terminal(capture_egress).unwrap());
    close_cord(
        &mut capture_wire,
        &mut sink,
        capture_egress,
        &mut source,
        capture_ingress,
        clips,
    );
    source.close_external_fore("context", track).unwrap();
    let mut closed = false;
    loop {
        assert!(Instant::now() < deadline, "split speech Play did not drain");
        let (source_status, sink_status, _, sequence) =
            pump(compute, &mut episodes, &mut wire, &mut source, &mut sink);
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
    assert_eq!(episodes.len(), 3);
    assert!(episodes.iter().all(|episode| episode.response().is_some()));
    let (_, audio) = sink.playback_reports().next().unwrap();
    let recovery_frames = audio.metrics.frames_committed - pre_recovery_frames.unwrap();
    assert!(recovery_frames > 0);
    assert_eq!(
        audio.last_reply_completion,
        Some(conduit_audio::ReplyPlaybackCompletion::Drained { reply: 2 })
    );
    println!("Third utterance produced {recovery_frames} new playback frames on the same Plays");
    assert_eq!(audio.metrics.underruns, 0);
    assert_eq!(audio.metrics.discontinuities, 0);
    println!(
        "Split Plan {} source Play {} speaker Play {} endpointed {captured} local PCM blocks and acknowledged consumption of {clips} uplink clips and {returned} reply events over loopback TCP and {} playback frames",
        plan.plan_id.as_str(),
        source.identity().active_play_id.as_str(),
        sink.identity().active_play_id.as_str(),
        audio.metrics.frames_committed
    );
    verify_remote_signs(
        &source,
        egress,
        capture_ingress,
        returned,
        clips,
        retention,
        source_sign_capacity,
    );
    verify_remote_signs(
        &sink,
        capture_egress,
        ingress,
        clips,
        returned,
        retention,
        sink_sign_capacity,
    );
    let pcm_fore_signs = sink
        .kernel_signs()
        .events()
        .filter(|event| {
            sink.kernel_signs()
                .remote_identity(event.sequence)
                .is_some_and(|identity| {
                    sink.kernel_identity().fore_endpoints.iter().any(|fore| {
                        fore.endpoint == identity.endpoint
                            && fore.cord == identity.cord
                            && fore.front_port_id.as_str() == "pcm"
                    })
                })
        })
        .count();
    assert_eq!(
        pcm_fore_signs, 1,
        "only the local PCM close should remain after drain"
    );

    let signs = sink.kernel_signs();
    let gap = signs
        .retention_gap()
        .expect("quiet tail must exceed transient evidence retention");
    assert!(gap.entries > 0);
    assert!(
        signs.events().count() as u64 + u64::from(gap.entries) > u64::from(retention.event_items),
        "retained and evicted Signs must exceed the admitted event horizon"
    );
    compute.release_remote_fragment(source).unwrap();
    speaker.release_remote_fragment(sink).unwrap();
}

fn verify_remote_signs(
    play: &AdmittedRemoteFragment,
    egress: RemoteEndpointId,
    ingress: RemoteEndpointId,
    sent: u64,
    received: u64,
    reservation: conduit_std_host::RemoteSignRetention,
    prepared_sign_capacity: usize,
) {
    use conduit_kernel::RemoteCordDirection::{Egress, Ingress};
    use KernelEventKind::*;
    let signs = play.kernel_signs();
    let mut outbound = [0; 4];
    let mut inbound = [0; 2];
    let mut total = 0;
    let mut local = BTreeMap::new();
    let mut events = 0;
    for event in signs.events() {
        events += 1;
        let Some(identity) = signs.remote_identity(event.sequence) else {
            assert!(!matches!(
                event.kind,
                RemoteValueOffered
                    | RemoteValueAccepted
                    | RemoteValueDelivered
                    | RemoteOutputClosed
                    | RemoteInputAdmitted
                    | RemoteInputClosed
            ));
            continue;
        };
        total += 1;
        if identity.endpoint != egress && identity.endpoint != ingress {
            let fore = play
                .kernel_identity()
                .fore_endpoints
                .iter()
                .find(|fore| fore.endpoint == identity.endpoint && fore.cord == identity.cord)
                .expect("lifecycle Sign must match a selected Cord or an exact local Fore");
            assert_eq!(
                identity.direction == Egress,
                fore.direction == conduit_core::PortDirection::Output
            );
            *local.entry(fore.front_port_id.as_str()).or_insert(0u64) += 1;
            continue;
        }
        let outbound_delivered = outbound[2];
        let count = match (identity.direction, event.kind) {
            (Egress, RemoteValueOffered) => &mut outbound[0],
            (Egress, RemoteValueAccepted) => &mut outbound[1],
            (Egress, RemoteValueDelivered) => &mut outbound[2],
            (Egress, RemoteOutputClosed) => &mut outbound[3],
            (Ingress, RemoteInputAdmitted) => &mut inbound[0],
            (Ingress, RemoteInputClosed) => &mut inbound[1],
            _ => panic!("unexpected remote lifecycle Sign {event:?} {identity:?}"),
        };
        let expected_endpoint = if identity.direction == Egress {
            egress
        } else {
            ingress
        };
        let session = play
            .sessions()
            .iter()
            .find(|item| item.endpoint == expected_endpoint)
            .unwrap();
        assert_eq!(identity.endpoint, expected_endpoint);
        assert_eq!(identity.cord, session.cord);
        let expected_sequence = match event.kind {
            // Producer closure can precede delivery of the final queued block.
            RemoteOutputClosed => outbound_delivered,
            RemoteInputClosed => received,
            _ => *count,
        };
        assert_eq!(
            identity.sequence, expected_sequence,
            "{event:?} {identity:?}"
        );
        *count += 1;
    }
    assert_eq!(outbound, [sent, sent, sent, 1]);
    assert_eq!(inbound, [received, 1]);
    let member_signs = 3 * sent + received + 2;
    assert_eq!(total, member_signs + local.values().sum::<u64>());
    assert!(events <= u64::from(reservation.event_items));
    // The prepared capacity also includes Sign budgets from the admitted Backs.
    assert_eq!(signs.allocation_capacity(), prepared_sign_capacity);
    assert!(prepared_sign_capacity >= usize::from(reservation.event_items) * 2);
    assert!(prepared_sign_capacity <= usize::from(u16::MAX) * 2);
    assert!(total <= events);
    println!(
        "Host {} retained {member_signs} selected-Line Signs and local Fore {local:?}, {total} lifecycle identities and {events} Signs with {prepared_sign_capacity} preallocated slots, gap {:?}",
        play.identity().host_id.as_str(), signs.retention_gap(),
    );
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
    let frame_bytes = sender
        .sessions()
        .get(egress)
        .unwrap()
        .binding()
        .attachment
        .limits
        .maximum_frame_bytes as usize;
    let mut wire = wire::FixtureLink::connect_loopback(frame_bytes);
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
    advance: impl FnMut(&mut AdmittedRemoteFragment) -> bool,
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
                sink.drive_fixture_ingress_delivery(ingress, sequence, advance)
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
