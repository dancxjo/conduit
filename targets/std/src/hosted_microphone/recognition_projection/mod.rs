//! Bounded acoustic projection for recognition while retaining raw capture.

use conduit_audio::PcmRenderAlignment;

/// Number of signed Q15 coefficients in the admitted local acoustic filter.
pub const PLAYBACK_FILTER_TAPS: usize = 192;
/// Ten milliseconds on the 16 kHz recognition grid.
pub const MAXIMUM_RECOGNITION_PROJECTION_FRAMES: usize = 160;

/// Borrowed playback reference resampled onto the microphone's recognition grid.
/// The caller supplies device-observed playback custody and the exact alignment.
pub struct AlignedPlayback<'a> {
    pub playback_stream: u64,
    pub capture_stream: u64,
    pub alignment: &'a PcmRenderAlignment,
    pub samples: &'a [i16],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecognitionProjectionOutcome {
    Projected,
    WarmingUp,
    MissingReference,
    WrongStream,
    WrongRange,
    UncertainAlignment,
    DiscontinuousCapture,
    ClippedCapture,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecognitionProjectionRefusal {
    InvalidStream,
    InvalidExtent,
    FrameOverflow,
}

/// Prepared fixed-size state. The output is a distinct derived signal and does
/// not assert that an utterance belongs to the Body or another speaker.
pub struct PreparedRecognitionProjection {
    capture_stream: u64,
    playback_stream: u64,
    maximum_uncertainty_frames: u64,
    coefficients_q15: [i16; PLAYBACK_FILTER_TAPS],
    history: [i16; 2 * PLAYBACK_FILTER_TAPS],
    history_frames: usize,
    next_slot: usize,
    expected_capture_frame: Option<u64>,
}

impl PreparedRecognitionProjection {
    pub fn new(
        capture_stream: u64,
        playback_stream: u64,
        maximum_uncertainty_frames: u64,
        coefficients_q15: [i16; PLAYBACK_FILTER_TAPS],
    ) -> Result<Self, RecognitionProjectionRefusal> {
        if capture_stream == 0 || playback_stream == 0 {
            return Err(RecognitionProjectionRefusal::InvalidStream);
        }
        Ok(Self {
            capture_stream,
            playback_stream,
            maximum_uncertainty_frames,
            coefficients_q15,
            history: [0; 2 * PLAYBACK_FILTER_TAPS],
            history_frames: 0,
            next_slot: 0,
            expected_capture_frame: None,
        })
    }

    /// Accept one contiguous raw mono PCM block and, when usable, subtract the
    /// predicted speaker signal into the separate borrowed output buffer.
    pub fn project(
        &mut self,
        capture_stream: u64,
        capture_frame: u64,
        raw: &[i16],
        playback: Option<AlignedPlayback<'_>>,
        recognition: &mut [i16],
    ) -> Result<RecognitionProjectionOutcome, RecognitionProjectionRefusal> {
        use RecognitionProjectionOutcome as Outcome;
        if raw.is_empty()
            || raw.len() > MAXIMUM_RECOGNITION_PROJECTION_FRAMES
            || recognition.len() != raw.len()
        {
            return Err(RecognitionProjectionRefusal::InvalidExtent);
        }
        let end_frame = capture_frame
            .checked_add(raw.len() as u64)
            .ok_or(RecognitionProjectionRefusal::FrameOverflow)?;
        let refusal = match playback {
            _ if capture_stream != self.capture_stream => Some(Outcome::WrongStream),
            _ if self
                .expected_capture_frame
                .is_some_and(|expected| expected != capture_frame) =>
            {
                Some(Outcome::DiscontinuousCapture)
            }
            _ if raw
                .iter()
                .any(|sample| matches!(*sample, i16::MIN | i16::MAX)) =>
            {
                Some(Outcome::ClippedCapture)
            }
            None => Some(Outcome::MissingReference),
            Some(ref reference)
                if reference.playback_stream != self.playback_stream
                    || reference.capture_stream != capture_stream =>
            {
                Some(Outcome::WrongStream)
            }
            Some(ref reference)
                if reference.alignment.capture_frame != capture_frame
                    || reference.samples.len() != raw.len() =>
            {
                Some(Outcome::WrongRange)
            }
            Some(ref reference)
                if reference.alignment.uncertainty_frames > self.maximum_uncertainty_frames =>
            {
                Some(Outcome::UncertainAlignment)
            }
            Some(_) => None,
        };
        if let Some(outcome) = refusal {
            self.history.fill(0);
            self.history_frames = 0;
            self.next_slot = 0;
            self.expected_capture_frame = None;
            recognition.copy_from_slice(raw);
            return Ok(outcome);
        }

        let playback = playback.expect("qualified reference");
        let warming_up = self.history_frames < PLAYBACK_FILTER_TAPS - 1;
        for ((&observed, &rendered), output) in
            raw.iter().zip(playback.samples).zip(&mut *recognition)
        {
            self.history[self.next_slot] = rendered;
            self.history[self.next_slot + PLAYBACK_FILTER_TAPS] = rendered;
            let history = &self.history[self.next_slot + 1..=self.next_slot + PLAYBACK_FILTER_TAPS];
            let predicted = history
                .iter()
                .zip(self.coefficients_q15.iter().copied())
                .map(|(&sample, coefficient)| i64::from(sample) * i64::from(coefficient))
                .sum::<i64>()
                / (1 << 15);
            *output =
                (i64::from(observed) - predicted).clamp(i16::MIN.into(), i16::MAX.into()) as i16;
            self.next_slot = (self.next_slot + 1) % PLAYBACK_FILTER_TAPS;
        }
        self.history_frames = (self.history_frames + raw.len()).min(PLAYBACK_FILTER_TAPS);
        self.expected_capture_frame = Some(end_frame);
        if warming_up {
            recognition.copy_from_slice(raw);
            return Ok(Outcome::WarmingUp);
        }
        Ok(Outcome::Projected)
    }
}

#[cfg(test)]
mod tests;
