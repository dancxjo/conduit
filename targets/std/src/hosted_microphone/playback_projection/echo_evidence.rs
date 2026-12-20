//! Signal evidence for one contiguous capture used in recognition.

use super::{PlaybackProjectionOutcome, RecognitionProjectionOutcome};

// The finite recognition provider admits at most six seconds of 16 kHz PCM.
const MAXIMUM_CAPTURE_FRAMES: u64 = 96_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackEchoEvidenceRefusal {
    WrongStream,
    DiscontinuousCapture,
    ExtentExceeded,
}

/// Energy over the same raw and derived frames. It is evidence of how much
/// of the capture the aligned speaker reference explains, without claiming
/// who spoke, what was said, or whether a user turn should be committed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaybackEchoSummary {
    pub capture_stream: u64,
    pub playback_stream: u64,
    pub first_capture_frame: u64,
    pub capture_frames: u64,
    pub projected_frames: u64,
    pub raw_energy: u64,
    pub projected_raw_energy: u64,
    pub residual_energy: u64,
}

pub struct PlaybackEchoEvidence(PlaybackEchoSummary);

impl PlaybackEchoEvidence {
    pub fn new(
        playback_stream: u64,
        capture_stream: u64,
        first_capture_frame: u64,
    ) -> Result<Self, PlaybackEchoEvidenceRefusal> {
        if playback_stream == 0 || capture_stream == 0 || playback_stream == capture_stream {
            return Err(PlaybackEchoEvidenceRefusal::WrongStream);
        }
        Ok(Self(PlaybackEchoSummary {
            playback_stream,
            capture_stream,
            first_capture_frame,
            capture_frames: 0,
            projected_frames: 0,
            raw_energy: 0,
            projected_raw_energy: 0,
            residual_energy: 0,
        }))
    }

    pub fn summary(&self) -> PlaybackEchoSummary {
        self.0
    }

    pub(super) fn check_block(
        &self,
        playback_stream: u64,
        capture_stream: u64,
        first: u64,
        frames: usize,
    ) -> Result<(), PlaybackEchoEvidenceRefusal> {
        if self.0.playback_stream != playback_stream || self.0.capture_stream != capture_stream {
            return Err(PlaybackEchoEvidenceRefusal::WrongStream);
        }
        let expected = self
            .0
            .first_capture_frame
            .checked_add(self.0.capture_frames);
        if expected != Some(first) {
            return Err(PlaybackEchoEvidenceRefusal::DiscontinuousCapture);
        }
        if self.0.capture_frames + frames as u64 > MAXIMUM_CAPTURE_FRAMES
            || first.checked_add(frames as u64).is_none()
        {
            return Err(PlaybackEchoEvidenceRefusal::ExtentExceeded);
        }
        Ok(())
    }

    pub(super) fn record(
        &mut self,
        raw: &[i16],
        derived: &[i16],
        outcome: &PlaybackProjectionOutcome,
    ) {
        let energy = |samples: &[i16]| {
            samples
                .iter()
                .map(|&sample| i64::from(sample).pow(2) as u64)
                .sum::<u64>()
        };
        let raw_energy = energy(raw);
        self.0.capture_frames += raw.len() as u64;
        self.0.raw_energy += raw_energy;
        self.0.residual_energy += energy(derived);
        if matches!(
            outcome,
            PlaybackProjectionOutcome::Recognition(
                RecognitionProjectionOutcome::Projected
                    | RecognitionProjectionOutcome::PhaseCorrected { .. }
            )
        ) {
            self.0.projected_frames += raw.len() as u64;
            self.0.projected_raw_energy += raw_energy;
        }
    }
}
