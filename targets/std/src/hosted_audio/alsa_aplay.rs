use super::{
    discover_alsa_playback, HostedPlaybackSelection, BUFFER_FRAMES, PERIOD_FRAMES, SAMPLE_RATE_HZ,
    SOURCE_CLOCK_ID,
};
use conduit_audio::{PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation};
use sha2::{Digest, Sha256};

use std::io::{self, Read, Write};
use std::process::{Child, ChildStderr, ChildStdin, Command, Stdio};
use std::time::Instant;

const MAXIMUM_DIAGNOSTIC_BYTES: usize = 4_096;

#[cfg(target_os = "linux")]
mod nonblocking;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackLifecycle {
    ResolvedAvailable,
    OpenedPrepared,
    Started,
    FirstFrameCommitted,
    Active,
    DrainRequested,
    Drained,
    StoppedClosed,
    Underrun,
    ProviderLost,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackFailure {
    StaleObservation,
    DeviceBusy,
    OpenFailed,
    InvalidPcm,
    DiscontinuousInput,
    StagingExceeded,
    Underrun,
    ProviderLost,
    WriteFailed,
    DrainFailed,
    CloseFailed,
    InvalidLifecycle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaybackMetrics {
    pub blocks_committed: u32,
    pub frames_committed: u64,
    pub discontinuities: u32,
    pub underruns: u32,
    pub first_commit_micros: Option<u64>,
    pub minimum_write_micros: Option<u64>,
    pub maximum_write_micros: Option<u64>,
    pub total_write_micros: u64,
    pub period_frames: u16,
    pub buffer_frames: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaybackReport {
    pub backend: &'static str,
    pub resource_pool_id: String,
    pub alsa_target: String,
    pub lifecycle: PlaybackLifecycle,
    pub metrics: PlaybackMetrics,
    /// Exact PCM bytes accepted by this selected sink's successful writes.
    pub committed_pcm_sha256: String,
    pub timing_class: &'static str,
    pub clock_correlation: &'static str,
    pub controlled_staging_bytes: u32,
    pub external_buffer_class: &'static str,
}

impl PlaybackMetrics {
    pub(super) const fn new() -> Self {
        Self {
            blocks_committed: 0,
            frames_committed: 0,
            discontinuities: 0,
            underruns: 0,
            first_commit_micros: None,
            minimum_write_micros: None,
            maximum_write_micros: None,
            total_write_micros: 0,
            period_frames: PERIOD_FRAMES,
            buffer_frames: BUFFER_FRAMES,
        }
    }
}

/// Finite direct-hardware playback session. The process is absent until the
/// first admitted PCM block crosses the Host Call boundary.
pub struct AlsaAplaySession {
    selection: HostedPlaybackSelection,
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    stderr: Option<ChildStderr>,
    lifecycle: PlaybackLifecycle,
    metrics: PlaybackMetrics,
    committed_pcm: Sha256,
    expected_start_frame: Option<u64>,
    play_started: Option<Instant>,
    #[cfg(target_os = "linux")]
    poll_writes: bool,
}

impl AlsaAplaySession {
    pub fn resolved(selection: HostedPlaybackSelection) -> Self {
        Self {
            selection,
            child: None,
            stdin: None,
            stderr: None,
            lifecycle: PlaybackLifecycle::ResolvedAvailable,
            metrics: PlaybackMetrics::new(),
            committed_pcm: Sha256::new(),
            expected_start_frame: None,
            play_started: None,
            #[cfg(target_os = "linux")]
            poll_writes: false,
        }
    }

    pub(super) fn drained_pcm(&self) -> Result<conduit_audio::ObservedPcmDrain, PlaybackFailure> {
        if !(matches!(
            self.lifecycle,
            PlaybackLifecycle::Drained | PlaybackLifecycle::StoppedClosed
        )) || self.metrics.blocks_committed == 0
        {
            return Err(PlaybackFailure::InvalidLifecycle);
        }
        Ok(conduit_audio::ObservedPcmDrain {
            frames: self.metrics.frames_committed,
            blocks: self.metrics.blocks_committed,
            pcm_sha256: self.committed_pcm.clone().finalize().into(),
        })
    }

    pub(super) fn reset_drained_reply(&mut self) -> Result<(), PlaybackFailure> {
        if !matches!(
            self.lifecycle,
            PlaybackLifecycle::Drained | PlaybackLifecycle::StoppedClosed
        ) || self.metrics.blocks_committed == 0
            || self.child.is_some()
            || self.stdin.is_some()
        {
            return Err(PlaybackFailure::InvalidLifecycle);
        }
        self.lifecycle = PlaybackLifecycle::ResolvedAvailable;
        #[cfg(target_os = "linux")]
        {
            self.poll_writes = false;
        }
        self.metrics = PlaybackMetrics::new();
        self.committed_pcm = Sha256::new();
        self.expected_start_frame = None;
        self.play_started = None;
        Ok(())
    }

    pub const fn lifecycle(&self) -> PlaybackLifecycle {
        self.lifecycle
    }

    pub const fn metrics(&self) -> PlaybackMetrics {
        self.metrics
    }

    pub fn report(&self) -> PlaybackReport {
        PlaybackReport {
            backend: "alsa-aplay-direct-hw@1",
            resource_pool_id: self.selection.pool_id().as_str().to_owned(),
            alsa_target: self.selection.alsa_target(),
            lifecycle: self.lifecycle,
            metrics: self.metrics,
            committed_pcm_sha256: format!("{:x}", self.committed_pcm.clone().finalize()),
            timing_class: "measured-hosted-best-effort",
            clock_correlation: "first-commit-monotonic-observed-no-hardware-timestamp-guarantee",
            controlled_staging_bytes: 0,
            external_buffer_class: "configured-alsa-hw-4096-frames",
        }
    }

    pub fn write_frame(&mut self, encoded: &[u8]) -> Result<(), PlaybackFailure> {
        #[cfg(target_os = "linux")]
        if self.poll_writes {
            return Err(PlaybackFailure::InvalidLifecycle);
        }
        let (header, payload) =
            PcmFrameHeader::decode_frame(encoded).map_err(|_| PlaybackFailure::InvalidPcm)?;
        self.validate_header(header)?;
        if self.child.is_none() {
            self.open()?;
        }
        if self.child_exited()? {
            return Err(self.classify_terminal_failure());
        }
        let started = Instant::now();
        let stdin = self
            .stdin
            .as_mut()
            .ok_or(PlaybackFailure::InvalidLifecycle)?;
        if let Err(error) = stdin.write_all(payload).and_then(|()| stdin.flush()) {
            return Err(self.classify_write_failure(error));
        }
        self.record_frame_commit(header, payload, started);
        Ok(())
    }

    fn record_frame_commit(&mut self, header: PcmFrameHeader, payload: &[u8], started: Instant) {
        if header.discontinuity {
            self.metrics.discontinuities = self.metrics.discontinuities.saturating_add(1);
        }
        self.committed_pcm.update(payload);
        let elapsed = micros(started.elapsed());
        self.metrics.minimum_write_micros = Some(
            self.metrics
                .minimum_write_micros
                .map_or(elapsed, |current| current.min(elapsed)),
        );
        self.metrics.maximum_write_micros = Some(
            self.metrics
                .maximum_write_micros
                .map_or(elapsed, |current| current.max(elapsed)),
        );
        self.metrics.total_write_micros = self.metrics.total_write_micros.saturating_add(elapsed);
        self.metrics.blocks_committed = self.metrics.blocks_committed.saturating_add(1);
        self.metrics.frames_committed = self
            .metrics
            .frames_committed
            .saturating_add(u64::from(header.frame_count));
        self.expected_start_frame = Some(
            header
                .start_frame
                .saturating_add(u64::from(header.frame_count)),
        );
        if self.metrics.blocks_committed == 1 {
            self.metrics.first_commit_micros =
                self.play_started.map(|start| micros(start.elapsed()));
            self.lifecycle = PlaybackLifecycle::FirstFrameCommitted;
        } else {
            self.lifecycle = PlaybackLifecycle::Active;
        }
    }

    pub fn drain(&mut self) -> Result<(), PlaybackFailure> {
        if !self.poll_drain()?.is_ready() {
            let status = self
                .child
                .as_mut()
                .ok_or(PlaybackFailure::InvalidLifecycle)?
                .wait()
                .map_err(|_| PlaybackFailure::DrainFailed)?;
            self.finish_drain(status)?;
        }
        self.lifecycle = PlaybackLifecycle::StoppedClosed;
        Ok(())
    }

    /// Close input once and observe the exact playback process without waiting.
    /// Pending retains the original session and does not acknowledge device drain.
    pub fn poll_drain(&mut self) -> Result<std::task::Poll<()>, PlaybackFailure> {
        use std::task::Poll;
        if self.child.is_none()
            || !matches!(
                self.lifecycle,
                PlaybackLifecycle::FirstFrameCommitted
                    | PlaybackLifecycle::Active
                    | PlaybackLifecycle::DrainRequested
            )
        {
            return Err(PlaybackFailure::InvalidLifecycle);
        }
        if self.lifecycle != PlaybackLifecycle::DrainRequested {
            self.lifecycle = PlaybackLifecycle::DrainRequested;
            self.stdin.take();
        }
        let child = self
            .child
            .as_mut()
            .ok_or(PlaybackFailure::InvalidLifecycle)?;
        match child.try_wait().map_err(|_| PlaybackFailure::DrainFailed)? {
            Some(status) => self.finish_drain(status).map(Poll::Ready),
            None => Ok(Poll::Pending),
        }
    }

    fn finish_drain(&mut self, status: std::process::ExitStatus) -> Result<(), PlaybackFailure> {
        if !status.success() {
            return Err(self.classify_terminal_failure());
        }
        self.lifecycle = PlaybackLifecycle::Drained;
        self.child.take();
        self.stderr.take();
        Ok(())
    }

    pub fn stop(&mut self) -> Result<(), PlaybackFailure> {
        self.stdin.take();
        if let Some(mut child) = self.child.take() {
            if child
                .try_wait()
                .map_err(|_| PlaybackFailure::CloseFailed)?
                .is_none()
            {
                child.kill().map_err(|_| PlaybackFailure::CloseFailed)?;
                child.wait().map_err(|_| PlaybackFailure::CloseFailed)?;
            }
        }
        self.stderr.take();
        self.lifecycle = PlaybackLifecycle::StoppedClosed;
        Ok(())
    }

    fn open(&mut self) -> Result<(), PlaybackFailure> {
        if let Err(failure) = self.selection.verify_executable_identity() {
            self.lifecycle = PlaybackLifecycle::ProviderLost;
            return Err(failure);
        }
        let current = discover_alsa_playback().map_err(|_| PlaybackFailure::ProviderLost)?;
        if !current.contains(&self.selection.observation) {
            self.lifecycle = PlaybackLifecycle::ProviderLost;
            return Err(PlaybackFailure::StaleObservation);
        }
        if let Err(failure) = self.selection.verify_executable_identity() {
            self.lifecycle = PlaybackLifecycle::ProviderLost;
            return Err(failure);
        }
        let target = self.selection.alsa_target();
        let buffer_size = format!("--buffer-size={BUFFER_FRAMES}");
        let mut child = Command::new("/usr/bin/aplay")
            .args([
                "--quiet",
                "--file-type=raw",
                "--format=S16_LE",
                "--rate=48000",
                "--channels=2",
                "--period-size=256",
                buffer_size.as_str(),
                "--disable-resample",
                "--disable-channels",
                "--disable-format",
                "--disable-softvol",
                "--fatal-errors",
                "--device",
                target.as_str(),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| PlaybackFailure::OpenFailed)?;
        self.stdin = child.stdin.take();
        self.stderr = child.stderr.take();
        self.child = Some(child);
        self.lifecycle = PlaybackLifecycle::OpenedPrepared;
        self.play_started = Some(Instant::now());
        self.lifecycle = PlaybackLifecycle::Started;
        Ok(())
    }

    fn validate_header(&self, header: PcmFrameHeader) -> Result<(), PlaybackFailure> {
        if header.representation != PcmSampleRepresentation::Signed16LittleEndian
            || header.sample_rate_hz != SAMPLE_RATE_HZ
            || header.layout != PcmChannelLayout::StereoLeftRight
            || header.frame_count == 0
            || header.frame_count > PERIOD_FRAMES
            || header.clock_id != SOURCE_CLOCK_ID
        {
            return Err(PlaybackFailure::InvalidPcm);
        }
        if let Some(expected) = self.expected_start_frame {
            if header.start_frame != expected && !header.discontinuity {
                return Err(PlaybackFailure::DiscontinuousInput);
            }
        }
        Ok(())
    }

    fn child_exited(&mut self) -> Result<bool, PlaybackFailure> {
        self.child
            .as_mut()
            .ok_or(PlaybackFailure::InvalidLifecycle)?
            .try_wait()
            .map(|status| status.is_some())
            .map_err(|_| PlaybackFailure::ProviderLost)
    }

    fn classify_write_failure(&mut self, error: io::Error) -> PlaybackFailure {
        // The child can close stdin after the pre-write exit check. Inspect
        // only a diagnostic already available, even if the child is still alive.
        if cfg!(unix)
            && error.kind() == io::ErrorKind::BrokenPipe
            && self
                .stderr
                .as_ref()
                .is_some_and(|stderr| crate::hosted_process::prepare_pipe(stderr).is_ok())
        {
            return self.classify_failure(PlaybackFailure::WriteFailed);
        }
        PlaybackFailure::WriteFailed
    }

    fn classify_terminal_failure(&mut self) -> PlaybackFailure {
        let fallback = if self.metrics.blocks_committed == 0 {
            self.lifecycle = PlaybackLifecycle::Failed;
            PlaybackFailure::OpenFailed
        } else {
            self.lifecycle = PlaybackLifecycle::ProviderLost;
            PlaybackFailure::ProviderLost
        };
        self.classify_failure(fallback)
    }

    fn classify_failure(&mut self, fallback: PlaybackFailure) -> PlaybackFailure {
        let mut diagnostic = [0_u8; MAXIMUM_DIAGNOSTIC_BYTES];
        let length = self
            .stderr
            .as_mut()
            .and_then(|stderr| stderr.read(&mut diagnostic).ok())
            .unwrap_or(0);
        let diagnostic = String::from_utf8_lossy(&diagnostic[..length]).to_ascii_lowercase();
        if diagnostic.contains("underrun") {
            self.metrics.underruns = self.metrics.underruns.saturating_add(1);
            self.lifecycle = PlaybackLifecycle::Underrun;
            PlaybackFailure::Underrun
        } else if diagnostic.contains("busy") {
            self.lifecycle = PlaybackLifecycle::Failed;
            PlaybackFailure::DeviceBusy
        } else {
            fallback
        }
    }
}

impl Drop for AlsaAplaySession {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn micros(duration: std::time::Duration) -> u64 {
    u64::try_from(duration.as_micros()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_core::{BootId, OfferGeneration};

    pub(super) fn selection() -> HostedPlaybackSelection {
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

    pub(super) fn frame(start: u64, discontinuity: bool) -> Vec<u8> {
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
        assert_eq!(session.metrics.discontinuities, 0);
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
            ("underrun", PlaybackFailure::Underrun, 1),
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
            assert_eq!(session.metrics().frames_committed, 0);
            assert!(!session.child_exited().unwrap());
        }
    }

    #[cfg(unix)]
    #[test]
    fn pending_device_drain_retains_a_cancellable_child() {
        let mut session = AlsaAplaySession::resolved(selection());
        let child = Command::new("/bin/sh")
            .args(["-c", "kill -STOP $$; exit 0"])
            .spawn()
            .unwrap();
        let child_id = child.id();
        session.child = Some(child);
        session.lifecycle = PlaybackLifecycle::FirstFrameCommitted;

        assert_eq!(session.poll_drain(), Ok(std::task::Poll::Pending));
        assert_eq!(session.lifecycle(), PlaybackLifecycle::DrainRequested);
        assert_eq!(session.child.as_ref().unwrap().id(), child_id);
        assert_eq!(session.poll_drain(), Ok(std::task::Poll::Pending));

        session.stop().unwrap();
        assert!(session.child.is_none());
        assert_eq!(session.lifecycle(), PlaybackLifecycle::StoppedClosed);
    }

    #[cfg(unix)]
    #[test]
    fn completed_device_drain_releases_the_original_child() {
        let mut session = AlsaAplaySession::resolved(selection());
        let mut child = Command::new("/bin/sh")
            .args(["-c", "exit 0"])
            .spawn()
            .unwrap();
        assert!(child.wait().unwrap().success());
        session.child = Some(child);
        session.lifecycle = PlaybackLifecycle::Active;

        assert_eq!(session.poll_drain(), Ok(std::task::Poll::Ready(())));
        assert!(session.child.is_none());
        assert_eq!(session.lifecycle(), PlaybackLifecycle::Drained);
    }

    #[test]
    fn wrong_profile_refuses_before_open() {
        let mut encoded = frame(0, false);
        encoded[1..5].copy_from_slice(&44_100_u32.to_le_bytes());
        let header = PcmFrameHeader::decode_frame(&encoded).unwrap().0;
        let session = AlsaAplaySession::resolved(selection());
        assert_eq!(
            session.validate_header(header),
            Err(PlaybackFailure::InvalidPcm)
        );
        assert!(session.child.is_none());
    }
}
