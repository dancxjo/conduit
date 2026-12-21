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

#[cfg(unix)]
#[test]
fn broken_pipe_classifies_only_available_diagnostics_without_waiting_for_exit() {
    for (diagnostic, expected, underruns) in [
        ("UNDERRUN", PlaybackFailure::Underrun, 1),
        ("Device or resource busy", PlaybackFailure::DeviceBusy, 0),
        ("", PlaybackFailure::WriteFailed, 0),
    ] {
        let mut child = Command::new("/bin/sh")
            .args([
                "-c",
                r#"if [ -n "$1" ]; then printf '%s\n' "$1" >&2; fi; exec 0<&-; printf R; exec /bin/sleep 30"#,
                "playback-child",
                diagnostic,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdout.take().unwrap().read_exact(&mut [0]).unwrap();
        let mut session = AlsaAplaySession::resolved(selection());
        session.stdin = child.stdin.take();
        session.stderr = child.stderr.take();
        session.child = Some(child);

        assert!(!session.child_exited().unwrap());
        assert_eq!(session.write_frame(&frame(0, false)), Err(expected));
        assert_eq!(session.metrics().underruns, underruns);
        assert_eq!(
            session.lifecycle(),
            if underruns == 1 {
                PlaybackLifecycle::Underrun
            } else {
                PlaybackLifecycle::Failed
            }
        );
        assert_eq!(session.metrics().blocks_committed, 0);
        assert_eq!(session.metrics().frames_committed, 0);
        assert!(!session.child_exited().unwrap());
    }
}

#[cfg(unix)]
#[test]
fn pending_process_drain_can_be_stopped_without_waiting_for_child_exit() {
    // A single child with no descendants and no PCM device.
    let child = Command::new("/bin/sleep").arg("30").spawn().unwrap();
    let mut session = AlsaAplaySession::resolved(selection());
    session.child = Some(child);
    session.lifecycle = PlaybackLifecycle::Active;
    assert_eq!(session.poll_drain(), Ok(false));
    assert_eq!(session.lifecycle(), PlaybackLifecycle::DrainRequested);
    session.stop().unwrap();
    assert_eq!(session.lifecycle(), PlaybackLifecycle::StoppedClosed);
    assert_eq!(session.poll_drain(), Err(PlaybackFailure::InvalidLifecycle));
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
