//! Map a device-observed render frame onto a microphone's frame grid.

use conduit_core::{MonotonicInstant, TemporalScale};

const NANOS_PER_SECOND: i128 = 1_000_000_000;

/// A provider's frame position and the observed time of that position.
///
/// The capture and playback clocks in PCM headers identify their respective
/// frame streams. The monotonic instant independently identifies Host, Boot
/// and time basis. A pipe write time or provider start time cannot stand in
/// for a sampled frame position.
#[derive(Debug, Clone, Copy)]
pub struct PcmPositionObservation<'a> {
    pub stream_clock: u64,
    pub frame: u64,
    pub instant: &'a MonotonicInstant,
    pub sample_rate_hz: u32,
    pub uncertainty_ns: u64,
}

/// Bounds from the caller's admitted acoustic and clock calibration.
///
/// The distance limit bounds how far the caller may extrapolate a device
/// observation. Observation uncertainty must include device clock drift over
/// that distance.
#[derive(Debug, Clone, Copy)]
pub struct PcmRenderAlignmentBounds {
    pub acoustic_delay_ns: u64,
    pub acoustic_uncertainty_ns: u64,
    pub maximum_anchor_distance_frames: u64,
    pub maximum_uncertainty_frames: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct PcmRenderAlignment {
    pub capture_frame: u64,
    pub uncertainty_frames: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PcmRenderAlignmentRefusal {
    InvalidClock,
    WrongClock,
    UnsupportedScale,
    WrongStream,
    UnsupportedRate,
    OutsideCaptureGrid,
    OutsideObservationWindow,
    Uncertain { frames: u64 },
}

/// Project a frame whose playback progress the caller already observed.
/// This is arithmetic on supplied observations. It does not attest that the
/// device emitted sound or that the microphone reobserved those samples.
pub fn align_pcm_render_frame(
    playback: PcmPositionObservation<'_>,
    capture: PcmPositionObservation<'_>,
    expected_streams: (u64, u64),
    render_frame: u64,
    bounds: PcmRenderAlignmentBounds,
) -> Result<PcmRenderAlignment, PcmRenderAlignmentRefusal> {
    use PcmRenderAlignmentRefusal as Refusal;
    let clock = playback.instant.clock();
    clock.validate().map_err(|_| Refusal::InvalidClock)?;
    if capture.instant.clock() != clock {
        return Err(Refusal::WrongClock);
    }
    if clock.scale() != TemporalScale::Nanoseconds {
        return Err(Refusal::UnsupportedScale);
    }
    if playback.stream_clock == 0
        || capture.stream_clock == 0
        || (playback.stream_clock, capture.stream_clock) != expected_streams
    {
        return Err(Refusal::WrongStream);
    }
    if !(8_000..=192_000).contains(&capture.sample_rate_hz)
        || !(8_000..=192_000).contains(&playback.sample_rate_hz)
    {
        return Err(Refusal::UnsupportedRate);
    }

    let playback_rate = i128::from(playback.sample_rate_hz);
    let capture_rate = i128::from(capture.sample_rate_hz);
    let denominator = NANOS_PER_SECOND * playback_rate;
    let time_ns = i128::from(playback.instant.ticks()) - i128::from(capture.instant.ticks())
        + i128::from(bounds.acoustic_delay_ns);
    let render_delta = i128::from(render_frame) - i128::from(playback.frame);
    let frame_numerator = i128::from(capture.frame) * denominator
        + render_delta * capture_rate * NANOS_PER_SECOND
        + time_ns * capture_rate * playback_rate;
    let rounded = (frame_numerator + denominator / 2).div_euclid(denominator);
    let capture_frame = u64::try_from(rounded).map_err(|_| Refusal::OutsideCaptureGrid)?;
    if render_frame.abs_diff(playback.frame) > bounds.maximum_anchor_distance_frames
        || capture_frame.abs_diff(capture.frame) > bounds.maximum_anchor_distance_frames
    {
        return Err(Refusal::OutsideObservationWindow);
    }

    let clock_uncertainty =
        i128::from(clock.uncertainty_ticks()) + (i128::from(clock.resolution_ticks()) + 1) / 2;
    let uncertainty_ns = 2 * clock_uncertainty
        + i128::from(playback.uncertainty_ns)
        + i128::from(capture.uncertainty_ns)
        + i128::from(bounds.acoustic_uncertainty_ns);
    let rounding = (frame_numerator - rounded * denominator).abs();
    let uncertainty_frames =
        (uncertainty_ns * capture_rate * playback_rate + rounding + denominator - 1) / denominator;
    let uncertainty_frames =
        u64::try_from(uncertainty_frames).map_err(|_| Refusal::OutsideCaptureGrid)?;
    if uncertainty_frames > bounds.maximum_uncertainty_frames {
        return Err(Refusal::Uncertain {
            frames: uncertainty_frames,
        });
    }
    Ok(PcmRenderAlignment {
        capture_frame,
        uncertainty_frames,
    })
}
