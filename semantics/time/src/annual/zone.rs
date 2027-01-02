//! Finite zone profiles, independent of system tzdata and local clock.
//! See IANA tzdb northamerica (Canada rules) and NEWS 2026b.
use super::AnnualRefusal::{self, *};
use crate::{
    AnnualBoundary, AnnualResolution, LocalDate, LocalDateTime, LocalTime, NamedTimeZone,
    TemporalInstant,
};
use conduit_core::{TemporalScale, UtcOffsetSeconds};

fn instant(date: LocalDate, time: LocalTime, hours: i32) -> Result<TemporalInstant, AnnualRefusal> {
    let local = conduit_core::LocalDateTime::try_from(LocalDateTime { date, time })
        .map_err(|_| InvalidDate)?;
    let offset = UtcOffsetSeconds::new(hours * 3600).map_err(|_| OutsideZone)?;
    local
        .to_offset_instant(offset, TemporalScale::Nanoseconds)
        .map_err(|_| OutsideZone)?
        .try_into()
        .map_err(|_| OutsideZone)
}

fn sunday(year: i32, month: u8, from: u8) -> Result<u8, AnnualRefusal> {
    let first = LocalDate::new(year, month, from).map_err(|_| InvalidDate)?;
    let bits = crate::temporal_recurrence_civil::weekday(first).bits();
    Ok(from + 6 - bits.trailing_zeros() as u8)
}

fn vancouver(
    date: LocalDate,
    time: LocalTime,
    permanent: bool,
) -> Result<AnnualResolution, AnnualRefusal> {
    let year = date.year();
    if !(2007..=2037).contains(&year) {
        return Err(OutsideZone);
    }
    let moment = (date.month(), date.day(), time.hour());
    let march = sunday(year, 3, 8)?;
    let november = sunday(year, 11, 1)?;
    let hours = if permanent && year > 2026 {
        -7
    } else if moment < (3, march, 2) {
        -8
    } else if moment == (3, march, 2) {
        let before = LocalTime::new(1, 59, 59, 999_999_999).map_err(|_| InvalidDate)?;
        let after = LocalTime::new(3, 0, 0, 0).map_err(|_| InvalidDate)?;
        return AnnualResolution::gap(instant(date, after, -7)?, instant(date, before, -8)?)
            .map_err(|_| OutsideZone);
    } else if (permanent && year == 2026) || moment < (11, november, 1) {
        -7
    } else if moment == (11, november, 1) {
        return AnnualResolution::fold(instant(date, time, -7)?, instant(date, time, -8)?)
            .map_err(|_| OutsideZone);
    } else {
        -8
    };
    AnnualResolution::unique(instant(date, time, hours)?).map_err(|_| OutsideZone)
}

fn rules(zone: &NamedTimeZone) -> Result<Option<bool>, AnnualRefusal> {
    match (zone.identity().as_str(), zone.rule_set().as_str()) {
        ("Etc/UTC", "tzdb/2026a" | "tzdb/2026b") => Ok(None),
        ("America/Vancouver", "tzdb/2026a") => Ok(Some(false)),
        ("America/Vancouver", "tzdb/2026b") => Ok(Some(true)),
        _ => Err(UnsupportedZoneRules),
    }
}

pub(super) fn resolve(
    date: LocalDate,
    boundary: &AnnualBoundary,
) -> Result<AnnualResolution, AnnualRefusal> {
    let (date, time, zone) = match boundary {
        AnnualBoundary::DateOnly => return Ok(AnnualResolution::Floating),
        AnnualBoundary::AtTime(v) => (date, *v.time(), v.zone()),
        AnnualBoundary::EndExclusive(v) => (
            crate::temporal_recurrence_civil::next_date(date).map_err(|_| OutsideZone)?,
            LocalTime::new(0, 0, 0, 0).map_err(|_| InvalidDate)?,
            v.zone(),
        ),
    };
    match rules(zone)? {
        None => AnnualResolution::unique(instant(date, time, 0)?).map_err(|_| OutsideZone),
        Some(permanent) => vancouver(date, time, permanent),
    }
}

pub(super) fn validate(boundary: &AnnualBoundary) -> Result<(), AnnualRefusal> {
    match boundary {
        AnnualBoundary::DateOnly => Ok(()),
        AnnualBoundary::AtTime(v) => rules(v.zone()).map(|_| ()),
        AnnualBoundary::EndExclusive(v) => rules(v.zone()).map(|_| ()),
    }
}
