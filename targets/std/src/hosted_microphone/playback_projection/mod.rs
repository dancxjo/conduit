//! Bring observed native stereo playback onto the microphone recognition grid.
use super::{
    AlignedPlayback, PreparedRecognitionProjection, RecognitionProjectionOutcome,
    RecognitionProjectionRefusal, MAXIMUM_RECOGNITION_PROJECTION_FRAMES, PLAYBACK_FILTER_TAPS,
};
use crate::hosted_audio::{PlaybackRenderReference, RenderReferenceRefusal};
use conduit_audio::{
    align_pcm_render_frame, PcmPositionObservation, PcmRenderAlignmentBounds,
    PcmRenderAlignmentRefusal,
};

mod echo_admission;
mod echo_evidence;
pub use echo_admission::{
    PlaybackEchoTurn, PlaybackEchoTurnDisposition, PlaybackEchoTurnLimits, PlaybackEchoTurnRefusal,
};
pub use echo_evidence::{
    BoundPlaybackEcho, PlaybackEchoEvidence, PlaybackEchoEvidenceRefusal, PlaybackEchoSummary,
    RecognitionInterval,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackProjectionEvidenceRefusal {
    Projection(RecognitionProjectionRefusal),
    Evidence(PlaybackEchoEvidenceRefusal),
}

const PLAYBACK_RATE: u32 = 48_000;
const CAPTURE_RATE: u32 = 16_000;
const RATIO: usize = (PLAYBACK_RATE / CAPTURE_RATE) as usize;
const MAXIMUM_STEREO_FRAMES: usize = RATIO * MAXIMUM_RECOGNITION_PROJECTION_FRAMES;

/// One exact native playback range and two device-qualified observations.
pub struct ObservedPlaybackWindow<'a, 'admission> {
    pub retained: &'a PlaybackRenderReference<'admission>,
    pub first_frame: u64,
    pub playback: PcmPositionObservation<'a>,
    pub capture: PcmPositionObservation<'a>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PlaybackProjectionOutcome {
    Recognition(RecognitionProjectionOutcome),
    AlignmentRefused(PcmRenderAlignmentRefusal),
    ReferenceRefused(RenderReferenceRefusal),
}

/// Prepared local bridge. Both PCM scratch areas are fixed and counted in the
/// instance size. Neither the microphone nor the playback provider waits here.
pub struct PreparedPlaybackProjection {
    playback_stream: u64,
    capture_stream: u64,
    alignment_bounds: PcmRenderAlignmentBounds,
    speech: PreparedRecognitionProjection,
    stereo: [[i16; 2]; MAXIMUM_STEREO_FRAMES],
    mono: [i16; MAXIMUM_RECOGNITION_PROJECTION_FRAMES],
}

impl PreparedPlaybackProjection {
    pub fn new(
        playback_stream: u64,
        capture_stream: u64,
        alignment_bounds: PcmRenderAlignmentBounds,
        coefficients_q15: [i16; PLAYBACK_FILTER_TAPS],
    ) -> Result<Self, RecognitionProjectionRefusal> {
        Ok(Self {
            playback_stream,
            capture_stream,
            alignment_bounds,
            speech: PreparedRecognitionProjection::new(
                capture_stream,
                playback_stream,
                alignment_bounds.maximum_uncertainty_frames,
                coefficients_q15,
            )?,
            stereo: [[0; 2]; MAXIMUM_STEREO_FRAMES],
            mono: [0; MAXIMUM_RECOGNITION_PROJECTION_FRAMES],
        })
    }

    /// Collect signal evidence from the same projection sent to recognition.
    /// The raw microphone block remains available to the capture consumer.
    pub fn project_with_echo_evidence(
        &mut self,
        capture_frame: u64,
        raw: &[i16],
        window: Option<ObservedPlaybackWindow<'_, '_>>,
        recognition: &mut [i16],
        evidence: &mut PlaybackEchoEvidence,
    ) -> Result<PlaybackProjectionOutcome, PlaybackProjectionEvidenceRefusal> {
        evidence
            .check_block(
                self.playback_stream,
                self.capture_stream,
                capture_frame,
                raw.len(),
            )
            .map_err(PlaybackProjectionEvidenceRefusal::Evidence)?;
        let has_playback_reference = window.is_some();
        let outcome = self
            .project(self.capture_stream, capture_frame, raw, window, recognition)
            .map_err(PlaybackProjectionEvidenceRefusal::Projection)?;
        evidence.record(raw, recognition, has_playback_reference, &outcome);
        Ok(outcome)
    }

    /// Preserve the independent microphone observation and generate the
    /// recognition input. Refused alignment or playback custody passes raw
    /// samples through and returns the corresponding reason.
    pub fn project(
        &mut self,
        capture_stream: u64,
        capture_frame: u64,
        raw: &[i16],
        window: Option<ObservedPlaybackWindow<'_, '_>>,
        recognition: &mut [i16],
    ) -> Result<PlaybackProjectionOutcome, RecognitionProjectionRefusal> {
        use PlaybackProjectionOutcome as Outcome;
        if raw.is_empty()
            || raw.len() > MAXIMUM_RECOGNITION_PROJECTION_FRAMES
            || recognition.len() != raw.len()
        {
            return Err(RecognitionProjectionRefusal::InvalidExtent);
        }
        let Some(window) = window else {
            return self
                .speech
                .project(capture_stream, capture_frame, raw, None, recognition)
                .map(Outcome::Recognition);
        };

        let alignment = if window.playback.sample_rate_hz == PLAYBACK_RATE
            && window.capture.sample_rate_hz == CAPTURE_RATE
        {
            align_pcm_render_frame(
                window.playback,
                window.capture,
                (self.playback_stream, self.capture_stream),
                window.first_frame,
                self.alignment_bounds,
            )
        } else {
            Err(PcmRenderAlignmentRefusal::UnsupportedRate)
        };
        let alignment = match alignment {
            Ok(alignment) => alignment,
            Err(error) => {
                self.speech
                    .project(capture_stream, capture_frame, raw, None, recognition)?;
                return Ok(Outcome::AlignmentRefused(error));
            }
        };

        let stereo = &mut self.stereo[..raw.len() * RATIO];
        if let Err(error) = window.retained.copy_observed_for(
            self.playback_stream,
            window.playback.instant.clock(),
            window.first_frame,
            stereo,
        ) {
            self.speech
                .project(capture_stream, capture_frame, raw, None, recognition)?;
            return Ok(Outcome::ReferenceRefused(error));
        }
        let mono = &mut self.mono[..raw.len()];
        for (native, sample) in stereo.as_chunks::<RATIO>().0.iter().zip(&mut *mono) {
            // A three-frame box average plus stereo downmix on the fixed 3:1
            // grid. Calibration has to cover this exact projection as well as
            // the speaker, room path and microphone.
            let total: i32 = native.iter().flatten().copied().map(i32::from).sum();
            *sample = (total / (2 * RATIO) as i32) as i16;
        }
        self.speech
            .project(
                capture_stream,
                capture_frame,
                raw,
                Some(AlignedPlayback {
                    playback_stream: self.playback_stream,
                    capture_stream,
                    alignment: &alignment,
                    samples: mono,
                }),
                recognition,
            )
            .map(Outcome::Recognition)
    }
}

#[cfg(test)]
mod tests;
