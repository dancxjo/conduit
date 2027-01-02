//! Finite selected calendar conversion. Preparation resolves a single request
//! atomically. Play only transports the prepared, self-describing result.
mod calendar;
mod zone;
use crate::{AnnualBatch, AnnualOccurrence, AnnualRequest};
use conduit_plot::rust_binding::{BoundedSequence, NativeRustBinding};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AnnualRefusal {
    InvalidRequest,
    InvalidDate,
    OutsideCalendar,
    UnsupportedCalendarRules,
    OutsideZone,
    UnsupportedZoneRules,
    Window,
    Fuel,
    Capacity,
}

impl AnnualRequest {
    /// The selected `time/resolve-annual@1` realization accepts Gregorian
    /// (`gregorian`, `gregorian/v1`, months 01–12, years 1971–2099) or fixed
    /// Hebrew (`hebrew`, `hebrew-fixed/v1`, years 5732–5859) daytime dates.
    /// Hebrew leap years distinguish Adar-I and Adar-II from common Adar.
    /// Timed boundaries accept Etc/UTC and America/Vancouver (2007–2037),
    /// using only tzdb/2026a or tzdb/2026b. Exact instants use Unix UTC
    /// nanoseconds. EndExclusive requests the following civil midnight.
    /// A fold retains both candidates and a gap retains adjacent instants.
    /// Re-resolve a future window with a new zone revision in a new request.
    /// Earlier batches keep their original labels, rules and evidence.
    ///
    /// Expand a half-open ordinal window. Exclusions consume fuel without
    /// renumbering later occurrences. A missing leap month refuses the whole
    /// request unless the caller explicitly excluded that ordinal.
    pub fn resolve(&self) -> Result<AnnualBatch, AnnualRefusal> {
        use AnnualRefusal::*;
        let start = *self.first_ordinal();
        let count = *self.count();
        if !(1..=8).contains(&count) || start > 32 - count {
            return Err(Window);
        }
        if *self.fuel() < count {
            return Err(Fuel);
        }
        // Also check decoded records that did not use a checked constructor.
        let value = self.clone().into_structured().map_err(|_| InvalidRequest)?;
        Self::from_structured(value).map_err(|_| InvalidRequest)?;
        let origin = calendar::resolve(self.label(), 0)?;
        zone::validate(self.boundary())?;
        let mut occurrences = BoundedSequence::new();
        for ordinal in start..start + count {
            if self.excluded_mask() & (1u32 << ordinal) != 0 {
                continue;
            }
            let date = if ordinal == 0 {
                origin
            } else {
                calendar::resolve(self.label(), ordinal)?
            };
            let resolution = zone::resolve(date, self.boundary())?;
            let occurrence =
                AnnualOccurrence::new(date, ordinal, resolution).map_err(|_| Capacity)?;
            occurrences.push(occurrence).map_err(|_| Capacity)?;
        }
        AnnualBatch::new(occurrences, self.clone()).map_err(|_| Capacity)
    }
}
