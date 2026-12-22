use super::selected_speaker::{PreparedAplayStart, SpeakerCheckFailure};
use super::{
    discover_alsa_playback, HostedPlaybackSelection, BUFFER_FRAMES, PERIOD_FRAMES,
    REPLY_BUFFER_FRAMES, SAMPLE_RATE_HZ, SOURCE_CLOCK_ID,
};
use conduit_audio::{
    PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation, ReplyPlaybackCompletion,
};
use sha2::{Digest, Sha256};

use std::io::{Read, Write};
use std::process::{Child, ChildStderr, ChildStdin, Command, Stdio};
use std::time::Instant;

mod reply_playback;

const MAXIMUM_DIAGNOSTIC_BYTES: usize = 4_096;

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
    WriteTimedOut,
    DrainFailed,
    DrainTimedOut,
    CloseFailed,
    CloseTimedOut,
    InvalidLifecycle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaybackMetrics {
    pub blocks_committed: u32,
    pub frames_committed: u64,
    pub discontinuities: u32,
    pub underruns: u32,
    pub first_commit_micros: Option<u64>,
    /// Longest interval between successful writes to the local playback pipe.
    /// Measures host pipe timing and includes idle time between replies.
    pub maximum_inter_commit_micros: Option<u64>,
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
    pub last_reply_completion: Option<ReplyPlaybackCompletion>,
    /// Exact PCM bytes accepted by this selected sink's successful writes.
    pub committed_pcm_sha256: String,
    pub timing_class: &'static str,
    pub clock_correlation: &'static str,
    pub controlled_staging_bytes: u32,
    pub external_buffer_class: &'static str,
}

impl PlaybackMetrics {
    const fn new() -> Self {
        Self {
            blocks_committed: 0,
            frames_committed: 0,
            discontinuities: 0,
            underruns: 0,
            first_commit_micros: None,
            maximum_inter_commit_micros: None,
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
    prepared_start: Option<Box<PreparedAplayStart>>,
    retired: bool,
    next_reply: u64,
    last_reply_completion: Option<ReplyPlaybackCompletion>,
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    stderr: Option<ChildStderr>,
    lifecycle: PlaybackLifecycle,
    metrics: PlaybackMetrics,
    committed_pcm: Sha256,
    expected_start_frame: Option<u64>,
    play_started: Option<Instant>,
    last_commit: Option<Instant>,
}

impl AlsaAplaySession {
    pub fn resolved(selection: HostedPlaybackSelection) -> Self {
        Self {
            selection,
            prepared_start: None,
            retired: false,
            next_reply: 0,
            last_reply_completion: None,
            child: None,
            stdin: None,
            stderr: None,
            lifecycle: PlaybackLifecycle::ResolvedAvailable,
            metrics: PlaybackMetrics::new(),
            committed_pcm: Sha256::new(),
            expected_start_frame: None,
            play_started: None,
            last_commit: None,
        }
    }

    pub(super) fn resolved_checked(
        selection: HostedPlaybackSelection,
        reply: bool,
    ) -> Result<Self, String> {
        let prepared = Box::new(PreparedAplayStart::prepare(&selection, reply)?);
        let mut session = Self::resolved(selection);
        if reply {
            session.metrics.buffer_frames = REPLY_BUFFER_FRAMES;
        }
        session.prepared_start = Some(prepared);
        Ok(session)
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
            last_reply_completion: self.last_reply_completion,
            committed_pcm_sha256: format!("{:x}", self.committed_pcm.clone().finalize()),
            timing_class: "measured-hosted-best-effort",
            clock_correlation: "first-commit-monotonic-observed-no-hardware-timestamp-guarantee",
            controlled_staging_bytes: 0,
            external_buffer_class: if self.metrics.buffer_frames == REPLY_BUFFER_FRAMES {
                "configured-alsa-hw-24000-frames"
            } else {
                "configured-alsa-hw-1024-frames"
            },
        }
    }

    pub fn write_frame(&mut self, encoded: &[u8]) -> Result<(), PlaybackFailure> {
        if self.prepared_start.is_some()
            && (self.retired || self.lifecycle == PlaybackLifecycle::Failed)
        {
            return Err(PlaybackFailure::InvalidLifecycle);
        }
        let (header, payload) =
            PcmFrameHeader::decode_frame(encoded).map_err(|_| PlaybackFailure::InvalidPcm)?;
        self.validate_header(header)?;
        if self.child.is_none() {
            self.open()?;
        }
        if self.child_exited()? {
            return Err(self.classify_terminal_failure(self.lifecycle));
        }
        let started = Instant::now();
        let stdin = self
            .stdin
            .as_mut()
            .ok_or(PlaybackFailure::InvalidLifecycle)?;
        if self.prepared_start.is_some() {
            if let Err(failure) =
                super::bounded_pipe::write_frame(stdin, payload, super::bounded_pipe::WRITE_LIMIT)
            {
                self.stdin.take();
                self.lifecycle = PlaybackLifecycle::Failed;
                return Err(failure);
            }
        } else {
            stdin
                .write_all(payload)
                .and_then(|()| stdin.flush())
                .map_err(|_| PlaybackFailure::WriteFailed)?;
        }
        let committed = Instant::now();
        self.committed_pcm.update(payload);
        self.record_commit_timing(started, committed);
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
        if self.lifecycle == PlaybackLifecycle::Started {
            self.lifecycle = PlaybackLifecycle::FirstFrameCommitted;
        } else {
            self.lifecycle = PlaybackLifecycle::Active;
        }
        Ok(())
    }

    fn record_commit_timing(&mut self, started: Instant, committed: Instant) {
        if let Some(previous) = self.last_commit.replace(committed) {
            let gap = micros(committed.duration_since(previous));
            self.metrics.maximum_inter_commit_micros = Some(
                self.metrics
                    .maximum_inter_commit_micros
                    .map_or(gap, |maximum| maximum.max(gap)),
            );
        } else {
            self.metrics.first_commit_micros = self
                .play_started
                .map(|start| micros(committed.duration_since(start)));
        }
        let elapsed = micros(committed.duration_since(started));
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
    }

    pub fn drain(&mut self) -> Result<(), PlaybackFailure> {
        if self.child.is_none() || self.lifecycle == PlaybackLifecycle::StoppedClosed {
            return Err(PlaybackFailure::InvalidLifecycle);
        }
        let previous_lifecycle = self.lifecycle;
        self.lifecycle = PlaybackLifecycle::DrainRequested;
        self.stdin.take();
        if let (Some(child), Ok(stamp)) = (
            self.child.as_ref(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH),
        ) {
            eprintln!("conduit-proof playback-end stage=member-stdin-closed pid={} frames_committed={} epoch_ns={}", child.id(), self.metrics.frames_committed, stamp.as_nanos());
        }
        let child = self
            .child
            .as_mut()
            .ok_or(PlaybackFailure::InvalidLifecycle)?;
        let status = if self.prepared_start.is_some() {
            match super::bounded_pipe::drain_child(child, super::bounded_pipe::DRAIN_LIMIT) {
                Ok(status) => status,
                Err(failure) => {
                    self.lifecycle = PlaybackLifecycle::Failed;
                    return Err(failure);
                }
            }
        } else {
            child.wait().map_err(|_| PlaybackFailure::DrainFailed)?
        };
        if !status.success() {
            return Err(self.classify_terminal_failure(previous_lifecycle));
        }
        self.lifecycle = PlaybackLifecycle::Drained;
        self.child.take();
        self.stderr.take();
        self.lifecycle = PlaybackLifecycle::StoppedClosed;
        Ok(())
    }

    pub fn stop(&mut self) -> Result<(), PlaybackFailure> {
        self.retired = true;
        self.stdin.take();
        if let Some(child) = self.child.as_mut() {
            if self.prepared_start.is_some() {
                if let Err(failure) = super::bounded_pipe::stop_child(child) {
                    self.lifecycle = PlaybackLifecycle::Failed;
                    return Err(failure);
                }
            } else {
                if child
                    .try_wait()
                    .map_err(|_| PlaybackFailure::CloseFailed)?
                    .is_none()
                {
                    child.kill().map_err(|_| PlaybackFailure::CloseFailed)?;
                    child.wait().map_err(|_| PlaybackFailure::CloseFailed)?;
                }
            }
        }
        self.child.take();
        self.stderr.take();
        self.lifecycle = PlaybackLifecycle::StoppedClosed;
        Ok(())
    }

    fn open(&mut self) -> Result<(), PlaybackFailure> {
        let mut child = if let Some(prepared) = &mut self.prepared_start {
            if let Err(failure) = prepared.speaker.verify(&self.selection, &|| false) {
                self.lifecycle = PlaybackLifecycle::ProviderLost;
                return Err(match failure {
                    SpeakerCheckFailure::Stale => PlaybackFailure::StaleObservation,
                    SpeakerCheckFailure::ExecutableChanged | SpeakerCheckFailure::Cancelled => {
                        PlaybackFailure::ProviderLost
                    }
                });
            }
            prepared
                .command
                .spawn_stdin_only()
                .map_err(|_| PlaybackFailure::OpenFailed)?
        } else {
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
            Command::new("/usr/bin/aplay")
                .args(super::startup_chime::ARGUMENTS)
                .arg(target)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|_| PlaybackFailure::OpenFailed)?
        };
        self.stdin = child.stdin.take();
        self.stderr = child.stderr.take();
        self.child = Some(child);
        if self.prepared_start.is_some() {
            let stdin_ready = self
                .stdin
                .as_ref()
                .is_some_and(|pipe| crate::hosted_process::prepare_pipe(pipe).is_ok());
            let stderr_ready = self
                .stderr
                .as_ref()
                .is_some_and(|pipe| crate::hosted_process::prepare_pipe(pipe).is_ok());
            if !stdin_ready || !stderr_ready {
                let _ = self.stop();
                self.lifecycle = PlaybackLifecycle::Failed;
                return Err(PlaybackFailure::OpenFailed);
            }
        }
        self.lifecycle = PlaybackLifecycle::OpenedPrepared;
        self.play_started = Some(Instant::now());
        self.lifecycle = PlaybackLifecycle::Started;
        Ok(())
    }

    fn validate_header(&mut self, header: PcmFrameHeader) -> Result<(), PlaybackFailure> {
        let maximum_frames = if self.metrics.buffer_frames == REPLY_BUFFER_FRAMES {
            conduit_semantic_catalog::AUDIO_PLAY_REPLY_ALSA_MAXIMUM_FRAMES
        } else {
            PERIOD_FRAMES
        };
        if header.representation != PcmSampleRepresentation::Signed16LittleEndian
            || header.sample_rate_hz != SAMPLE_RATE_HZ
            || header.layout != PcmChannelLayout::StereoLeftRight
            || header.frame_count == 0
            || header.frame_count > maximum_frames
            || header.clock_id != SOURCE_CLOCK_ID
        {
            return Err(PlaybackFailure::InvalidPcm);
        }
        if let Some(expected) = self.expected_start_frame {
            if header.start_frame != expected && !header.discontinuity {
                return Err(PlaybackFailure::DiscontinuousInput);
            }
            if header.discontinuity {
                self.metrics.discontinuities = self.metrics.discontinuities.saturating_add(1);
            }
        } else if header.discontinuity {
            self.metrics.discontinuities = 1;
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

    fn classify_terminal_failure(&mut self, prior_lifecycle: PlaybackLifecycle) -> PlaybackFailure {
        let mut diagnostic = [0_u8; MAXIMUM_DIAGNOSTIC_BYTES];
        let length = self
            .stderr
            .as_mut()
            .and_then(|stderr| stderr.read(&mut diagnostic).ok())
            .unwrap_or(0);
        let contains = |token: &[u8]| {
            diagnostic[..length]
                .windows(token.len())
                .any(|window| window.eq_ignore_ascii_case(token))
        };
        if contains(b"underrun") {
            self.metrics.underruns = self.metrics.underruns.saturating_add(1);
            self.lifecycle = PlaybackLifecycle::Underrun;
            PlaybackFailure::Underrun
        } else if contains(b"busy") {
            self.lifecycle = PlaybackLifecycle::Failed;
            PlaybackFailure::DeviceBusy
        } else if prior_lifecycle == PlaybackLifecycle::Started {
            self.lifecycle = PlaybackLifecycle::Failed;
            PlaybackFailure::OpenFailed
        } else {
            self.lifecycle = PlaybackLifecycle::ProviderLost;
            PlaybackFailure::ProviderLost
        }
    }
}

impl Drop for AlsaAplaySession {
    fn drop(&mut self) {
        if self.stop().is_err() {
            // Last owner fallback. Explicit stop retains custody so a retained
            // fragment can retry cleanup before releasing its speaker pool.
            if let Some(child) = self.child.as_mut() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

fn micros(duration: std::time::Duration) -> u64 {
    u64::try_from(duration.as_micros()).unwrap_or(u64::MAX)
}

#[cfg(test)]
#[path = "alsa_aplay_tests.rs"]
mod tests;
