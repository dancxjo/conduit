//! Selected calendar arithmetic for civil daytime dates (no sunset inference).
//! Fixed-day arithmetic follows Reingold & Dershowitz, Calendrical Calculations,
//! Hebrew calendar chapter. The supported range keeps all intermediates in i64.
use super::AnnualRefusal;
use super::AnnualRefusal::*;
use crate::{CalendarDateIntent, LocalDate};
use conduit_core::{
    LocalDateTime, TemporalInstant, TemporalScale, UtcOffsetSeconds, UNIX_UTC_CLOCK_BASIS,
};

pub(super) fn resolve(label: &CalendarDateIntent, ordinal: u8) -> Result<LocalDate, AnnualRefusal> {
    let year = label
        .year()
        .checked_add(i32::from(ordinal))
        .ok_or(OutsideCalendar)?;
    let day = *label.day();
    let code = label.month_code().as_str();
    match (
        label.calendar_identity().as_str(),
        label.rule_set_identity().as_str(),
    ) {
        ("gregorian", "gregorian/v1") => {
            if !(1971..=2099).contains(&year) {
                return Err(OutsideCalendar);
            }
            let month = match code.as_bytes() {
                [b'0', d @ b'1'..=b'9'] => d - b'0',
                [b'1', d @ b'0'..=b'2'] => 10 + d - b'0',
                _ => return Err(InvalidDate),
            };
            let date = LocalDate::new(year, month, day).map_err(|_| InvalidDate)?;
            date.validate().map_err(|_| InvalidDate)?;
            Ok(date)
        }
        ("hebrew", "hebrew-fixed/v1") => hebrew(year, code, day),
        _ => Err(UnsupportedCalendarRules),
    }
}

// Accumulated lunar months and parts at Tishri. First postpone forbidden
// weekdays, then prevent a 356-day common year or a 382-day leap year.
fn elapsed(year: i64) -> i64 {
    let months = (235 * year - 234) / 19;
    let days = 29 * months + (12_084 + 13_753 * months) / 25_920;
    days + i64::from(3 * (days + 1) % 7 < 3)
}

fn new_year(year: i64) -> i64 {
    let base = elapsed(year);
    let delay = if elapsed(year + 1) - base == 356 {
        2
    } else if base - elapsed(year - 1) == 382 {
        1
    } else {
        0
    };
    base + delay - 1_373_427
}

fn hebrew(year: i32, code: &str, day: u8) -> Result<LocalDate, AnnualRefusal> {
    if !(5732..=5859).contains(&year) {
        return Err(OutsideCalendar);
    }
    let start = new_year(year.into());
    let length = new_year(i64::from(year) + 1) - start;
    let leap = length > 355;
    let months = [
        ("Tishri", 30),
        ("Heshvan", 29 + i64::from(length % 10 == 5)),
        ("Kislev", 30 - i64::from(length % 10 == 3)),
        ("Tevet", 29),
        ("Shevat", 30),
        ("Adar-I", if leap { 30 } else { 0 }),
        (if leap { "Adar-II" } else { "Adar" }, 29),
        ("Nisan", 30),
        ("Iyar", 29),
        ("Sivan", 30),
        ("Tammuz", 29),
        ("Av", 30),
        ("Elul", 29),
    ];
    let mut fixed = start;
    for (month, days) in months {
        if month == code {
            if day == 0 || i64::from(day) > days {
                return Err(InvalidDate);
            }
            let unix_days = fixed + i64::from(day) - 1 - 719_163;
            let coordinate = TemporalInstant {
                clock_basis: UNIX_UTC_CLOCK_BASIS.into(),
                resolution_ticks: 1,
                uncertainty_ticks: 0,
                scale: TemporalScale::Seconds,
                ticks: u64::try_from(unix_days).map_err(|_| OutsideCalendar)? * 86400,
            };
            let local = LocalDateTime::from_offset_instant(
                &coordinate,
                UtcOffsetSeconds::new(0).map_err(|_| OutsideCalendar)?,
            )
            .map_err(|_| OutsideCalendar)?;
            return local.date.try_into().map_err(|_| InvalidDate);
        }
        fixed += days;
    }
    Err(InvalidDate)
}
