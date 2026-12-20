//! Exact ALSA buffering and startup policy for each direct playback realization.
use super::{PlaybackMetrics, BUFFER_FRAMES, PERIOD_FRAMES, SAMPLE_RATE_HZ};
use std::io;
use std::process::{Child, Command, Stdio};

#[derive(Clone, Copy)]
pub(in super::super) struct AlsaPlaybackTiming {
    pub(in super::super) buffer_frames: u16,
    start_delay_micros: Option<u32>,
    pub(super) maximum_pcm_frames: u16,
    pub(in super::super) startup_policy: &'static str,
    pub(super) external_buffer_class: &'static str,
}

impl AlsaPlaybackTiming {
    pub(in super::super) const DIRECT: Self = Self {
        buffer_frames: BUFFER_FRAMES,
        start_delay_micros: None,
        maximum_pcm_frames: PERIOD_FRAMES,
        startup_policy: "start-on-first-committed-frame",
        external_buffer_class: "configured-alsa-hw-8192-frames",
    };

    // The selected speaker can hold 341 ms of PCM. At 48 kHz, the
    // 250 ms threshold leaves capacity for more blocks while playing.
    pub(in super::super) const OBSERVED_REPLY: Self = Self {
        buffer_frames: 16_384,
        start_delay_micros: Some(250_000),
        maximum_pcm_frames: conduit_semantic_catalog::AUDIO_OBSERVED_REPLY_BLOCK_FRAMES,
        startup_policy: "start-after-12000-device-frames-or-drain",
        external_buffer_class: "configured-alsa-hw-16384-frames",
    };

    pub(super) fn metrics(self) -> PlaybackMetrics {
        PlaybackMetrics {
            buffer_frames: self.buffer_frames,
            ..PlaybackMetrics::new()
        }
    }

    pub(super) fn spawn(self, target: &str) -> io::Result<Child> {
        let mut command = Command::new("/usr/bin/aplay");
        command.args([
            "--quiet",
            "--file-type=raw",
            "--format=S16_LE",
            "--channels=2",
            &format!("--rate={SAMPLE_RATE_HZ}"),
            &format!("--period-size={PERIOD_FRAMES}"),
            &format!("--buffer-size={}", self.buffer_frames),
            "--disable-resample",
            "--disable-channels",
            "--disable-format",
            "--disable-softvol",
            "--fatal-errors",
            "--device",
            target,
        ]);
        if let Some(delay) = self.start_delay_micros {
            command.arg(format!("--start-delay={delay}"));
        }
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
    }
}
