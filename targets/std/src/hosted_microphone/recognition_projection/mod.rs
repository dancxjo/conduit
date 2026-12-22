//! Bounded acoustic projection for recognition while retaining raw capture.

use conduit_audio::PcmRenderAlignment;

/// Number of signed Q15 coefficients in the admitted local acoustic filter.
pub const PLAYBACK_FILTER_TAPS: usize = 192;
/// Ten milliseconds on the 16 kHz recognition grid.
pub const MAXIMUM_RECOGNITION_PROJECTION_FRAMES: usize = 160;
const MAXIMUM_PHASE_CORRECTION: u64 = 2;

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
    PhaseCorrected { delay_frames: i8 },
    WarmingUp,
    WeakReference,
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
    predicted: [i32; MAXIMUM_RECOGNITION_PROJECTION_FRAMES],
    expected_capture_frame: Option<u64>,
}

impl PreparedRecognitionProjection {
    /// Coefficients follow chronological sample order: the final tap
    /// multiplies the newest playback sample.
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
            predicted: [0; MAXIMUM_RECOGNITION_PROJECTION_FRAMES],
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
        let prediction = &mut self.predicted[..raw.len()];
        for (&rendered, output) in playback.samples.iter().zip(&mut *prediction) {
            self.history[self.next_slot] = rendered;
            self.history[self.next_slot + PLAYBACK_FILTER_TAPS] = rendered;
            let history = &self.history[self.next_slot + 1..=self.next_slot + PLAYBACK_FILTER_TAPS];
            // A 192-tap sum of signed 16-bit Q15 products narrowed after
            // division is bounded by 192 times the largest 16-bit sample.
            *output = (history
                .iter()
                .zip(self.coefficients_q15.iter().copied())
                .map(|(&sample, coefficient)| i64::from(sample) * i64::from(coefficient))
                .sum::<i64>()
                / (1 << 15)) as i32;
            self.next_slot = (self.next_slot + 1) % PLAYBACK_FILTER_TAPS;
        }
        self.history_frames = (self.history_frames + raw.len()).min(PLAYBACK_FILTER_TAPS);
        self.expected_capture_frame = Some(end_frame);
        if warming_up {
            recognition.copy_from_slice(raw);
            return Ok(Outcome::WarmingUp);
        }
        let radius = playback
            .alignment
            .uncertainty_frames
            .min(MAXIMUM_PHASE_CORRECTION) as usize;
        let delay = supported_delay(raw, prediction, radius);
        let PredictionOverlap {
            observed,
            predicted,
            offset,
        } = overlap(raw, prediction, delay);
        let Some((gain_q15, _)) = supported_gain(observed, predicted) else {
            recognition.copy_from_slice(raw);
            return Ok(Outcome::WeakReference);
        };
        recognition.copy_from_slice(raw);
        let mut input_energy = 0_i64;
        let mut output_energy = 0_i64;
        for ((&observed, &predicted), output) in observed
            .iter()
            .zip(predicted)
            .zip(&mut recognition[offset..])
        {
            let subtraction = i64::from(predicted) * gain_q15 / (1 << 15);
            *output =
                (i64::from(observed) - subtraction).clamp(i16::MIN.into(), i16::MAX.into()) as i16;
            input_energy += i64::from(observed).pow(2);
            output_energy += i64::from(*output).pow(2);
        }
        if output_energy >= input_energy {
            recognition.copy_from_slice(raw);
            return Ok(Outcome::WeakReference);
        }
        Ok(if delay == 0 {
            Outcome::Projected
        } else {
            Outcome::PhaseCorrected {
                delay_frames: delay,
            }
        })
    }
}

struct PredictionOverlap<'a> {
    observed: &'a [i16],
    predicted: &'a [i32],
    offset: usize,
}

fn overlap<'a>(observed: &'a [i16], predicted: &'a [i32], delay: i8) -> PredictionOverlap<'a> {
    let offset = delay.max(0) as usize;
    let render_offset = (-delay).max(0) as usize;
    let frames = observed.len() - delay.unsigned_abs() as usize;
    PredictionOverlap {
        observed: &observed[offset..offset + frames],
        predicted: &predicted[render_offset..render_offset + frames],
        offset,
    }
}

/// Compare the same capture interior for every candidate in the admitted
/// alignment uncertainty. Prefer nominal timing unless there is a distinct
/// increase in explained capture energy.
fn supported_delay(observed: &[i16], predicted: &[i32], radius: usize) -> i8 {
    if radius == 0 || observed.len() <= 2 * radius {
        return 0;
    }
    let end = observed.len() - radius;
    let interior = &observed[radius..end];
    let score = |delay: i8| {
        let begin = radius.checked_add_signed(-isize::from(delay)).unwrap();
        let count = interior.len();
        supported_gain(interior, &predicted[begin..begin + count]).map_or(0, |(_, score)| score)
    };
    let nominal = score(0);
    let mut best = nominal + nominal / 16;
    let mut selected = 0;
    let radius = radius as i8;
    for delay in -radius..=radius {
        let energy = score(delay);
        if energy > best {
            best = energy;
            selected = delay;
        }
    }
    selected
}

// Only attenuate when the independently aligned prediction agrees with the
// observed PCM. The gain stays within the calibrated prediction. The caller
// still owns speech event attribution and the original microphone observation.
fn supported_gain(observed: &[i16], predicted: &[i32]) -> Option<(i64, i128)> {
    let (mut observed_energy, mut predicted_energy, mut cross) = (0_i64, 0_i64, 0_i64);
    for (&observed, &predicted) in observed.iter().zip(predicted) {
        let (observed, predicted) = (i64::from(observed), i64::from(predicted));
        observed_energy += observed * observed;
        predicted_energy += predicted * predicted;
        cross += observed * predicted;
    }
    if cross <= 0
        || i128::from(cross).pow(2) * 16
            < i128::from(observed_energy) * i128::from(predicted_energy)
    {
        return None;
    }
    let explained_energy = i128::from(cross).pow(2) / i128::from(predicted_energy);
    if cross * 4 >= predicted_energy * 3 {
        return Some((1 << 15, explained_energy));
    }
    let gain = (i128::from(cross) << 15) / i128::from(predicted_energy);
    Some((i64::try_from(gain).ok()?, explained_energy))
}

#[cfg(test)]
mod tests;
