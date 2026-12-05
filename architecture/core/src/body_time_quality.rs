//! Admission of bounded Body time over an operation's local horizon.

use crate::body_time::BodyClockProjection;
use alloc::string::String;
use serde::{Deserialize, Serialize};

use crate::{
    BodyClockCorrelation, BodyTimeEstimate, BodyTimeRefusal, MonotonicClockIdentity,
    MonotonicDuration, MonotonicInstant, TemporalScale, MAXIMUM_TEMPORAL_IDENTITY_BYTES,
};

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BodyTimeTolerance {
    ticks: u64,
    scale: TemporalScale,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BodyTimeRequirement {
    body_basis: String,
    tolerance: BodyTimeTolerance,
    horizon: MonotonicDuration,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(clippy::large_enum_variant)]
pub enum BodyTimeQuality {
    Ready {
        now: BodyTimeEstimate,
        horizon: BodyTimeEstimate,
    },
    Degrading {
        now: BodyTimeEstimate,
        reason: BodyTimeRefusal,
    },
    Unsupported {
        reason: BodyTimeRefusal,
    },
}

struct HorizonProjection {
    now: BodyClockProjection,
    horizon: Result<(u64, BodyClockProjection), BodyTimeRefusal>,
}

impl BodyTimeTolerance {
    pub const fn new(ticks: u64, scale: TemporalScale) -> Self {
        Self { ticks, scale }
    }

    pub const fn ticks(self) -> u64 {
        self.ticks
    }

    pub const fn scale(self) -> TemporalScale {
        self.scale
    }
}

impl BodyTimeRequirement {
    pub fn assess_with_execution_bounds(
        &self,
        correlation: &BodyClockCorrelation,
        sample: &MonotonicInstant,
        transport_uncertainty: MonotonicDuration,
        scheduler_uncertainty: MonotonicDuration,
    ) -> BodyTimeQuality {
        match self.execution_tolerance(transport_uncertainty, scheduler_uncertainty) {
            Ok(ticks) => self.assess_with_tolerance(correlation, sample, ticks),
            Err(reason) => BodyTimeQuality::Unsupported { reason },
        }
    }

    /// Evaluate the exact same current and horizon bounds without owning any
    /// diagnostic provenance strings. A successful call certifies readiness.
    pub fn require_ready_with_execution_bounds(
        &self,
        correlation: &BodyClockCorrelation,
        sample: &MonotonicInstant,
        transport_uncertainty: MonotonicDuration,
        scheduler_uncertainty: MonotonicDuration,
    ) -> Result<(), BodyTimeRefusal> {
        self.require_ready_at_ticks(
            correlation,
            sample.clock(),
            sample.ticks(),
            transport_uncertainty,
            scheduler_uncertainty,
        )
    }

    /// Check a fresh reading on an independently selected clock without
    /// constructing an owned instant or diagnostic projection.
    pub fn require_ready_at_ticks(
        &self,
        correlation: &BodyClockCorrelation,
        clock: &MonotonicClockIdentity,
        ticks: u64,
        transport_uncertainty: MonotonicDuration,
        scheduler_uncertainty: MonotonicDuration,
    ) -> Result<(), BodyTimeRefusal> {
        let tolerance = self.execution_tolerance(transport_uncertainty, scheduler_uncertainty)?;
        self.project_horizon(correlation, clock, ticks, tolerance)?
            .horizon
            .map(|_| ())
    }

    fn execution_tolerance(
        &self,
        transport: MonotonicDuration,
        scheduler: MonotonicDuration,
    ) -> Result<u64, BodyTimeRefusal> {
        if transport.scale() != self.tolerance.scale()
            || scheduler.scale() != self.tolerance.scale()
        {
            return Err(BodyTimeRefusal::InvalidHorizon);
        }
        transport
            .ticks()
            .checked_add(scheduler.ticks())
            .and_then(|uncertainty| self.tolerance.ticks().checked_sub(uncertainty))
            .ok_or(BodyTimeRefusal::InsufficientQuality)
    }

    pub fn new(
        body_basis: String,
        tolerance: BodyTimeTolerance,
        horizon: MonotonicDuration,
    ) -> Result<Self, BodyTimeRefusal> {
        if body_basis.is_empty() || body_basis.len() > MAXIMUM_TEMPORAL_IDENTITY_BYTES {
            return Err(BodyTimeRefusal::DifferentBody);
        }
        Ok(Self {
            body_basis,
            tolerance,
            horizon,
        })
    }

    pub fn body_basis(&self) -> &str {
        &self.body_basis
    }

    pub const fn tolerance(&self) -> BodyTimeTolerance {
        self.tolerance
    }

    pub const fn horizon(&self) -> MonotonicDuration {
        self.horizon
    }

    pub fn valid_basis(&self) -> bool {
        !self.body_basis.is_empty() && self.body_basis.len() <= MAXIMUM_TEMPORAL_IDENTITY_BYTES
    }

    pub fn assess(
        &self,
        correlation: &BodyClockCorrelation,
        sample: &MonotonicInstant,
    ) -> BodyTimeQuality {
        self.assess_with_tolerance(correlation, sample, self.tolerance.ticks())
    }

    fn assess_with_tolerance(
        &self,
        correlation: &BodyClockCorrelation,
        sample: &MonotonicInstant,
        tolerance: u64,
    ) -> BodyTimeQuality {
        let HorizonProjection { now, horizon } =
            match self.project_horizon(correlation, sample.clock(), sample.ticks(), tolerance) {
                Ok(projections) => projections,
                Err(reason) => return BodyTimeQuality::Unsupported { reason },
            };
        let now = match correlation.own_projection(sample.clock(), sample.ticks(), now) {
            Ok(now) => now,
            Err(reason) => return BodyTimeQuality::Unsupported { reason },
        };
        match horizon.and_then(|(ticks, estimate)| {
            correlation.own_projection(sample.clock(), ticks, estimate)
        }) {
            Ok(horizon) => BodyTimeQuality::Ready { now, horizon },
            Err(reason) => BodyTimeQuality::Degrading { now, reason },
        }
    }

    fn project_horizon(
        &self,
        correlation: &BodyClockCorrelation,
        clock: &MonotonicClockIdentity,
        ticks: u64,
        tolerance: u64,
    ) -> Result<HorizonProjection, BodyTimeRefusal> {
        if self.body_basis != correlation.body_basis()
            || self.tolerance.scale() != correlation.body_scale()
        {
            return Err(BodyTimeRefusal::DifferentBody);
        }
        let now = correlation.project_ticks(clock, ticks, true)?;
        if !within_tolerance(&now, tolerance) {
            return Err(BodyTimeRefusal::InsufficientQuality);
        }
        let horizon = (|| {
            let local = convert_duration(self.horizon, clock.scale())
                .ok_or(BodyTimeRefusal::InvalidHorizon)?;
            let ticks = ticks
                .checked_add(local.ticks())
                .ok_or(BodyTimeRefusal::InvalidHorizon)?;
            let estimate = correlation.project_ticks(clock, ticks, true)?;
            if !within_tolerance(&estimate, tolerance) {
                return Err(BodyTimeRefusal::InsufficientQuality);
            }
            Ok((ticks, estimate))
        })();
        Ok(HorizonProjection { now, horizon })
    }
}

impl BodyTimeQuality {
    pub fn validate(&self) -> Result<(), BodyTimeRefusal> {
        match self {
            Self::Ready { now, horizon } => {
                now.validate()?;
                horizon.validate()?;
                if now.body_basis != horizon.body_basis
                    || now.scale != horizon.scale
                    || now.generation != horizon.generation
                    || now.local_sample.clock() != horizon.local_sample.clock()
                    || now.local_sample.ticks() > horizon.local_sample.ticks()
                    || now.center_ticks > horizon.center_ticks
                {
                    return Err(BodyTimeRefusal::InvalidEstimate);
                }
            }
            Self::Degrading { now, .. } => now.validate()?,
            Self::Unsupported { .. } => {}
        }
        Ok(())
    }
}

fn convert_duration(
    duration: MonotonicDuration,
    scale: TemporalScale,
) -> Option<MonotonicDuration> {
    let source_nanos = nanos_per_tick(duration.scale());
    let target_nanos = nanos_per_tick(scale);
    let nanos = u128::from(duration.ticks()).checked_mul(source_nanos)?;
    let rounded_ticks = nanos.checked_add(target_nanos - 1)? / target_nanos;
    Some(MonotonicDuration::new(
        u64::try_from(rounded_ticks).ok()?,
        scale,
    ))
}

const fn nanos_per_tick(scale: TemporalScale) -> u128 {
    match scale {
        TemporalScale::Seconds => 1_000_000_000,
        TemporalScale::Milliseconds => 1_000_000,
        TemporalScale::Microseconds => 1_000,
        TemporalScale::Nanoseconds => 1,
    }
}

fn within_tolerance(estimate: &BodyClockProjection, ticks: u64) -> bool {
    estimate.center_ticks - estimate.earliest_ticks <= ticks
        && estimate.latest_ticks - estimate.center_ticks <= ticks
}
