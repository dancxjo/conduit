//! Project a PCM observation through evidence supplied by the capture realization.
use conduit_time::{NativeTemporalInstant, NativeTemporalScale};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureClockRefusal {
    InvalidAnchor,
    DifferentClock,
    OutsideExtent,
    Overflow,
}

pub struct CaptureClockAnchor {
    sample_clock: u64,
    sample_rate_hz: u32,
    first_frame: u64,
    exclusive_end_frame: u64,
    first_observed_at: NativeTemporalInstant,
    maximum_projection_error_millis: u64,
}

impl CaptureClockAnchor {
    /// The error bound covers sample-rate drift over the entire admitted
    /// extent. The timestamp carries the uncertainty of the anchor itself.
    pub fn new(
        sample_clock: u64,
        sample_rate_hz: u32,
        first_frame: u64,
        exclusive_end_frame: u64,
        first_observed_at: NativeTemporalInstant,
        maximum_projection_error_millis: u64,
    ) -> Result<Self, CaptureClockRefusal> {
        if sample_clock == 0
            || sample_rate_hz == 0
            || first_frame >= exclusive_end_frame
            || *first_observed_at.scale() != NativeTemporalScale::Milliseconds
        {
            return Err(CaptureClockRefusal::InvalidAnchor);
        }
        Ok(Self {
            sample_clock,
            sample_rate_hz,
            first_frame,
            exclusive_end_frame,
            first_observed_at,
            maximum_projection_error_millis,
        })
    }

    pub fn observation_start(
        &self,
        sample_clock: u64,
        sample_rate_hz: u32,
        first_frame: u64,
        frame_count: u32,
    ) -> Result<NativeTemporalInstant, CaptureClockRefusal> {
        if (sample_clock, sample_rate_hz) != (self.sample_clock, self.sample_rate_hz) {
            return Err(CaptureClockRefusal::DifferentClock);
        }
        let end = first_frame
            .checked_add(u64::from(frame_count))
            .ok_or(CaptureClockRefusal::Overflow)?;
        if frame_count == 0 || first_frame < self.first_frame || end > self.exclusive_end_frame {
            return Err(CaptureClockRefusal::OutsideExtent);
        }
        let scaled = u128::from(first_frame - self.first_frame) * 1_000;
        let sample_rate = u128::from(sample_rate_hz);
        let elapsed =
            u64::try_from(scaled / sample_rate).map_err(|_| CaptureClockRefusal::Overflow)?;
        let anchor = &self.first_observed_at;
        let ticks = anchor
            .ticks()
            .checked_add(elapsed)
            .ok_or(CaptureClockRefusal::Overflow)?;
        let uncertainty = anchor
            .uncertainty_ticks()
            .checked_add(self.maximum_projection_error_millis)
            .and_then(|value| value.checked_add(u64::from(scaled % sample_rate != 0)))
            .ok_or(CaptureClockRefusal::Overflow)?;
        NativeTemporalInstant::new(
            anchor.clock_basis().clone(),
            *anchor.resolution_ticks(),
            NativeTemporalScale::Milliseconds,
            ticks,
            uncertainty,
        )
        .map_err(|_| CaptureClockRefusal::InvalidAnchor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retains_clock_and_conservatively_rounds_sample_position() {
        let at = NativeTemporalInstant::new(
            "clock/capture-host".into(),
            1,
            NativeTemporalScale::Milliseconds,
            10_000,
            2,
        )
        .unwrap();
        let anchor = CaptureClockAnchor::new(7, 16_000, 100, 4_000, at, 3).unwrap();
        let start = anchor.observation_start(7, 16_000, 421, 160).unwrap();
        assert_eq!(start.clock_basis(), "clock/capture-host");
        assert_eq!(*start.ticks(), 10_020);
        assert_eq!(*start.uncertainty_ticks(), 6);
        assert!(matches!(
            anchor.observation_start(8, 16_000, 421, 160),
            Err(CaptureClockRefusal::DifferentClock)
        ));
        assert!(matches!(
            anchor.observation_start(7, 16_000, 3_900, 160),
            Err(CaptureClockRefusal::OutsideExtent)
        ));
        assert!(matches!(
            anchor.observation_start(7, 16_000, u64::MAX, 1),
            Err(CaptureClockRefusal::Overflow)
        ));
    }
}
