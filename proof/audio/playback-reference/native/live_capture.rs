//! Observe one uninterrupted capture handle across the reply Play.

use super::{observe_capture, read_capture, FixturePcm, BLOCK};
use std::{
    io, thread,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct CaptureContinuity {
    during_turn: u64,
    during_speaker: u64,
    after_turn: u64,
}

impl CaptureContinuity {
    pub(super) fn observe(
        &mut self,
        microphone: &FixturePcm,
        playback_running: bool,
    ) -> io::Result<()> {
        let frames = capture_block(microphone)?;
        self.during_turn += frames;
        if playback_running {
            self.during_speaker += frames;
        }
        thread::sleep(Duration::from_millis(3));
        Ok(())
    }

    pub(super) fn finish(mut self, microphone: &FixturePcm, played: bool) -> io::Result<()> {
        let deadline = Instant::now() + Duration::from_millis(250);
        while Instant::now() < deadline {
            self.after_turn += capture_block(microphone)?;
            thread::sleep(Duration::from_millis(3));
        }
        assert!(self.during_turn > 0 && self.after_turn >= 1_600);
        if played {
            assert!(self.during_speaker >= 480);
        } else {
            assert_eq!(self.during_speaker, 0);
        }
        eprintln!(
            "OVERLAP_CAPTURE_CONTINUITY {} {} {}",
            self.during_turn, self.during_speaker, self.after_turn,
        );
        Ok(())
    }
}

/// Read microphone PCM without retaining it. Any overrun or native refusal
/// invalidates the continuity check rather than restarting the endpoint.
fn capture_block(microphone: &FixturePcm) -> io::Result<u64> {
    let mut pcm = [0_i16; BLOCK];
    let frames = unsafe { read_capture(microphone.0.as_ptr(), pcm.as_mut_ptr(), BLOCK) };
    let mut queued = 0;
    let mut timestamp = 0;
    let status = unsafe { observe_capture(microphone.0.as_ptr(), &mut queued, &mut timestamp) };
    if !(0..=BLOCK as i64).contains(&frames) || status < 0 {
        return Err(io::Error::other(format!(
            "continuous microphone capture failed: read={frames}, status={status}"
        )));
    }
    Ok(frames as u64)
}

pub(super) fn speaker_running() -> bool {
    std::fs::read_to_string("/proc/asound/Device/pcm0p/sub0/status").is_ok_and(|status| {
        status.lines().any(|line| {
            line.strip_prefix("state:")
                .is_some_and(|state| matches!(state.trim(), "RUNNING" | "DRAINING"))
        })
    })
}
