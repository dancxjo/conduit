//! Observe one uninterrupted capture handle across the reply Play.

use super::{observe_capture, read_capture, FixturePcm, BLOCK, INPUT_STREAM, OUTPUT_STREAM};
use conduit_audio::PcmRenderAlignmentBounds;
use conduit_std_host::hosted_microphone::{
    PlaybackEchoEvidence, PlaybackProjectionOutcome, PreparedPlaybackProjection,
    RecognitionProjectionOutcome, PLAYBACK_FILTER_TAPS,
};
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
        let frames = capture_block(microphone, &mut [0; BLOCK])? as u64;
        self.during_turn += frames;
        if playback_running {
            self.during_speaker += frames;
        }
        thread::sleep(Duration::from_millis(3));
        Ok(())
    }

    pub(super) fn finish(mut self, microphone: &FixturePcm, played: bool) -> io::Result<u64> {
        let deadline = Instant::now() + Duration::from_millis(250);
        while Instant::now() < deadline {
            self.after_turn += capture_block(microphone, &mut [0; BLOCK])? as u64;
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
        Ok(self.during_turn + self.after_turn)
    }
}

/// Capture a separate, bounded question after the previous Play drained.
/// This extent has no observed concurrent render reference.
pub(super) fn record_follow_up(
    microphone: &FixturePcm,
    first_capture_frame: u64,
) -> io::Result<(Vec<u8>, PlaybackEchoEvidence)> {
    const FRAMES: usize = 41_600;
    let mut pcm = Vec::with_capacity(FRAMES * 2);
    let mut evidence =
        PlaybackEchoEvidence::new(OUTPUT_STREAM, INPUT_STREAM, first_capture_frame).unwrap();
    let mut projection = PreparedPlaybackProjection::new(
        OUTPUT_STREAM,
        INPUT_STREAM,
        PcmRenderAlignmentBounds {
            acoustic_delay_ns: 0,
            acoustic_uncertainty_ns: 0,
            maximum_anchor_distance_frames: 1,
            maximum_uncertainty_frames: 0,
        },
        [0; PLAYBACK_FILTER_TAPS],
    )
    .unwrap();
    let mut raw = [0; BLOCK];
    let mut derived = [0; BLOCK];
    let mut frames = 0;
    let deadline = Instant::now() + Duration::from_secs(4);
    while frames < FRAMES {
        assert!(Instant::now() < deadline);
        assert!(!speaker_running());
        let capacity = (FRAMES - frames).min(BLOCK);
        let count = capture_block(microphone, &mut raw[..capacity])?;
        if count != 0 {
            let outcome = projection
                .project_with_echo_evidence(
                    first_capture_frame + frames as u64,
                    &raw[..count],
                    None,
                    &mut derived[..count],
                    &mut evidence,
                )
                .unwrap();
            assert_eq!(
                outcome,
                PlaybackProjectionOutcome::Recognition(
                    RecognitionProjectionOutcome::MissingReference
                )
            );
            for sample in &derived[..count] {
                pcm.extend_from_slice(&sample.to_le_bytes());
            }
            frames += count;
        }
        thread::sleep(Duration::from_millis(3));
    }
    Ok((pcm, evidence))
}

/// Read microphone PCM without retaining it. Any overrun or native refusal
/// invalidates the continuity check rather than restarting the endpoint.
fn capture_block(microphone: &FixturePcm, pcm: &mut [i16]) -> io::Result<usize> {
    let frames = unsafe { read_capture(microphone.0.as_ptr(), pcm.as_mut_ptr(), pcm.len()) };
    let mut queued = 0;
    let mut timestamp = 0;
    let status = unsafe { observe_capture(microphone.0.as_ptr(), &mut queued, &mut timestamp) };
    if !(0..=pcm.len() as i64).contains(&frames) || status < 0 {
        return Err(io::Error::other(format!(
            "continuous microphone capture failed: read={frames}, status={status}"
        )));
    }
    Ok(frames as usize)
}

pub(super) fn speaker_running() -> bool {
    std::fs::read_to_string("/proc/asound/Device/pcm0p/sub0/status").is_ok_and(|status| {
        status.lines().any(|line| {
            line.strip_prefix("state:")
                .is_some_and(|state| matches!(state.trim(), "RUNNING" | "DRAINING"))
        })
    })
}
