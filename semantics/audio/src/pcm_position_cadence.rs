//! Check whether successive device position observations support one frame clock.

use crate::PcmPositionObservation;
use conduit_core::TemporalScale;

#[derive(Debug, PartialEq, Eq)]
pub enum PcmPositionCadence {
    Repeated,
    Advanced,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PcmPositionCadenceRefusal {
    InvalidClock,
    WrongClock,
    WrongStream,
    UnsupportedRate,
    Regressed,
    UnpairedAdvance,
    PhaseDiscontinuity { error_ns: u64 },
}

/// Compare two observations from the same active PCM stream. A repeated
/// driver snapshot supplies no new timing evidence. An advance is consistent
/// only if elapsed monotonic time and sample position agree within the
/// admitted phase error. This does not by itself qualify a timestamp source.
pub fn check_pcm_position_cadence(
    previous: PcmPositionObservation<'_>,
    current: PcmPositionObservation<'_>,
    maximum_phase_error_ns: u64,
) -> Result<PcmPositionCadence, PcmPositionCadenceRefusal> {
    use PcmPositionCadenceRefusal as Refusal;
    let clock = previous.instant.clock();
    clock.validate().map_err(|_| Refusal::InvalidClock)?;
    if clock != current.instant.clock() || clock.scale() != TemporalScale::Nanoseconds {
        return Err(Refusal::WrongClock);
    }
    if previous.stream_clock == 0 || previous.stream_clock != current.stream_clock {
        return Err(Refusal::WrongStream);
    }
    if previous.sample_rate_hz != current.sample_rate_hz
        || !(8_000..=192_000).contains(&current.sample_rate_hz)
    {
        return Err(Refusal::UnsupportedRate);
    }

    let frames = current
        .frame
        .checked_sub(previous.frame)
        .ok_or(Refusal::Regressed)?;
    let elapsed_ns = current
        .instant
        .ticks()
        .checked_sub(previous.instant.ticks())
        .ok_or(Refusal::Regressed)?;
    match (frames, elapsed_ns) {
        (0, 0) => return Ok(PcmPositionCadence::Repeated),
        (0, _) | (_, 0) => return Err(Refusal::UnpairedAdvance),
        _ => {}
    }

    let rate = i128::from(current.sample_rate_hz);
    let phase_error = (i128::from(frames) * 1_000_000_000 - i128::from(elapsed_ns) * rate).abs();
    let phase_error_ns = (phase_error + rate - 1) / rate;
    if phase_error_ns > i128::from(maximum_phase_error_ns) {
        return Err(Refusal::PhaseDiscontinuity {
            error_ns: u64::try_from(phase_error_ns).unwrap_or(u64::MAX),
        });
    }
    Ok(PcmPositionCadence::Advanced)
}
