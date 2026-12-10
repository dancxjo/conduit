use super::*;
use conduit_core::{BootId, OfferGeneration};

fn selection() -> HostedPlaybackSelection {
    HostedPlaybackSelection::from_observation(
        super::super::AlsaPlaybackObservation {
            card_index: 7,
            card_id: "TEST".into(),
            card_name: "Test Card".into(),
            device: 2,
            device_name: "Test PCM".into(),
            base_identity: "pci-test".into(),
        },
        BootId::from("boot-test"),
        OfferGeneration(3),
    )
}

#[cfg(conduit_prepared_process_layout)]
#[test]
fn checked_session_prepares_alsa_launch_without_opening_pcm() {
    let selected = selection().with_executable_sha256("ab".repeat(32)).unwrap();
    let session = AlsaAplaySession::resolved_checked(selected, false).unwrap();
    assert_eq!(session.lifecycle(), PlaybackLifecycle::ResolvedAvailable);
    assert!(session.child.is_none());
    assert!(session.stdin.is_none());
    assert!(session.prepared_start.is_some());
}

#[cfg(all(unix, conduit_prepared_process_layout))]
#[test]
fn checked_stop_reaps_a_live_child_and_is_idempotent() {
    use std::os::unix::process::CommandExt;
    let picked = selection().with_executable_sha256("ab".repeat(32)).unwrap();
    let mut session = AlsaAplaySession::resolved_checked(picked, false).unwrap();
    let child = Command::new("/bin/sleep")
        .arg("10")
        .process_group(0)
        .spawn()
        .unwrap();
    let pid = child.id();
    session.child = Some(child);
    session.lifecycle = PlaybackLifecycle::Failed;
    session.stop().unwrap();
    session.stop().unwrap();
    assert_eq!(session.lifecycle(), PlaybackLifecycle::StoppedClosed);
    assert!(session.child.is_none());
    assert!(!std::path::Path::new(&format!("/proc/{pid}")).exists());
}

fn frame(start: u64, discontinuity: bool) -> Vec<u8> {
    PcmFrameHeader::new(
        PcmSampleRepresentation::Signed16LittleEndian,
        SAMPLE_RATE_HZ,
        PcmChannelLayout::StereoLeftRight,
        PERIOD_FRAMES,
        SOURCE_CLOCK_ID,
        start,
        discontinuity,
    )
    .unwrap()
    .encode_frame(&[0; PERIOD_FRAMES as usize * super::super::CHANNELS as usize * 2])
    .unwrap()
}

#[test]
fn pipe_commit_spacing_tracks_successive_writes_separately() {
    use std::time::Duration;

    let mut session = AlsaAplaySession::resolved(selection());
    let origin = Instant::now();
    let at = |us| origin + Duration::from_micros(us);
    session.play_started = Some(origin);
    session.record_commit_timing(at(38), at(40));
    assert_eq!(session.metrics().first_commit_micros, Some(40));
    assert_eq!(session.metrics().maximum_inter_commit_micros, None);
    session.record_commit_timing(at(46), at(50));
    session.record_commit_timing(at(53), at(55));
    assert_eq!(session.metrics().maximum_inter_commit_micros, Some(10));
    assert_eq!(session.metrics().minimum_write_micros, Some(2));
    assert_eq!(session.metrics().maximum_write_micros, Some(4));
    assert_eq!(session.metrics().total_write_micros, 8);
}

#[test]
fn exact_pcm_and_continuity_are_validated_before_open() {
    let mut session = AlsaAplaySession::resolved(selection());
    assert_eq!(
        session.validate_header(PcmFrameHeader::decode_frame(&frame(0, false)).unwrap().0),
        Ok(())
    );
    session.expected_start_frame = Some(u64::from(PERIOD_FRAMES));
    assert_eq!(
        session.validate_header(PcmFrameHeader::decode_frame(&frame(999, false)).unwrap().0),
        Err(PlaybackFailure::DiscontinuousInput)
    );
    assert_eq!(
        session.validate_header(PcmFrameHeader::decode_frame(&frame(999, true)).unwrap().0),
        Ok(())
    );
    assert_eq!(session.metrics.discontinuities, 1);
    assert_eq!(session.lifecycle(), PlaybackLifecycle::ResolvedAvailable);
}

#[test]
fn changed_checked_executable_refuses_before_metadata_or_pcm_open() {
    let selected = selection().with_executable_sha256("0".repeat(64)).unwrap();
    let mut session = AlsaAplaySession::resolved(selected);
    assert_eq!(
        session.write_frame(&frame(0, false)),
        Err(PlaybackFailure::ProviderLost)
    );
    assert!(session.child.is_none());
    assert_eq!(session.lifecycle(), PlaybackLifecycle::ProviderLost);
    assert_eq!(session.metrics.frames_committed, 0);
}

#[test]
fn wrong_profile_refuses_before_open() {
    let mut encoded = frame(0, false);
    encoded[1..5].copy_from_slice(&44_100_u32.to_le_bytes());
    let header = PcmFrameHeader::decode_frame(&encoded).unwrap().0;
    let mut session = AlsaAplaySession::resolved(selection());
    assert_eq!(
        session.validate_header(header),
        Err(PlaybackFailure::InvalidPcm)
    );
    assert!(session.child.is_none());
}

#[cfg(conduit_prepared_process_layout)]
#[test]
fn reply_completion_reaps_child_and_flow_close_retires_session() {
    use conduit_audio::{PcmReplyEvent, PCM_REPLY_EVENT_PREFIX_BYTES};

    let picked = selection().with_executable_sha256("ab".repeat(32)).unwrap();
    let mut session = AlsaAplaySession::resolved_checked(picked, true).unwrap();
    assert_eq!(session.metrics().buffer_frames, REPLY_BUFFER_FRAMES);
    session.child = Some(Command::new("/bin/true").spawn().unwrap());
    session.lifecycle = PlaybackLifecycle::FirstFrameCommitted;
    assert_eq!(
        session.finish_reply_playback(),
        Err(PlaybackFailure::InvalidLifecycle)
    );
    let mut encoded = [0; PCM_REPLY_EVENT_PREFIX_BYTES];
    PcmReplyEvent::Completed { reply: 1 }
        .encode_into(&mut encoded)
        .unwrap();
    assert_eq!(
        session.play_reply_event(&encoded),
        Err(PlaybackFailure::DiscontinuousInput)
    );
    assert!(session.child.is_some());
    PcmReplyEvent::Completed { reply: 0 }
        .encode_into(&mut encoded)
        .unwrap();
    assert_eq!(
        session.play_reply_event(&encoded).unwrap(),
        Some(ReplyPlaybackCompletion::Drained { reply: 0 }),
    );
    assert!(session.child.is_none());
    assert!(!session.retired);
    assert_eq!(
        session.report().last_reply_completion,
        Some(ReplyPlaybackCompletion::Drained { reply: 0 }),
    );
    assert_eq!(
        session.play_reply_event(&encoded),
        Err(PlaybackFailure::DiscontinuousInput),
    );
    PcmReplyEvent::Completed { reply: 1 }
        .encode_into(&mut encoded)
        .unwrap();
    assert_eq!(
        session.play_reply_event(&encoded).unwrap(),
        Some(ReplyPlaybackCompletion::Empty { reply: 1 }),
    );
    assert_eq!(
        session.report().last_reply_completion,
        Some(ReplyPlaybackCompletion::Empty { reply: 1 }),
    );
    session.finish_reply_playback().unwrap();
    assert!(session.retired);
}
