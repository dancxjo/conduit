use conduit_plot::rust_binding::NativeRustBinding;
use conduit_time::{
    AnnualBoundary as Boundary, AnnualRefusal as Refusal, AnnualRequest as Request,
    AnnualResolution as Resolution, CalendarDateIntent as Label, LocalDate, LocalTime,
    NamedTimeZone,
};

fn label(year: i32, month: &str, day: u8) -> Label {
    let (calendar, rules) = if year > 5000 {
        ("hebrew", "hebrew-fixed/v1")
    } else {
        ("gregorian", "gregorian/v1")
    };
    Label::new(calendar.into(), day, month.into(), rules.into(), year).unwrap()
}

fn one(label: Label, boundary: Boundary) -> Resolution {
    let request = Request::new(boundary, 1, 0, 0, 1, label).unwrap();
    let batch = request.resolve().unwrap();
    assert_eq!(batch.request(), &request);
    batch.occurrences().as_slice()[0].resolution().clone()
}

#[test]
fn annual_nisan_preserves_intent_ordinals_and_exceptions() {
    let r = Request::new(Boundary::DateOnly, 4, 4, 0, 4, label(5784, "Nisan", 15)).unwrap();
    let batch = r.resolve().unwrap();
    let dates: Vec<_> = batch
        .occurrences()
        .as_slice()
        .iter()
        .map(|o| {
            assert_eq!(o.resolution(), &Resolution::Floating);
            (*o.ordinal(), *o.date())
        })
        .collect();
    assert_eq!(
        dates,
        vec![
            (0, LocalDate::new(2024, 4, 23).unwrap()),
            (1, LocalDate::new(2025, 4, 13).unwrap()),
            (3, LocalDate::new(2027, 4, 22).unwrap())
        ]
    );
    assert_eq!(
        conduit_time::AnnualBatch::from_structured(batch.clone().into_structured().unwrap())
            .unwrap(),
        batch
    );
    let next = Request::new(Boundary::DateOnly, 2, 4, 2, 2, r.label().clone())
        .unwrap()
        .resolve()
        .unwrap();
    assert_eq!(
        next.occurrences().as_slice(),
        &batch.occurrences().as_slice()[2..]
    );
}

#[test]
fn calendar_validity_is_versioned_and_finite() {
    for l in [
        label(2025, "02", 29),
        label(2024, "04", 31),
        label(5785, "Adar-II", 1),
        label(5784, "Adar", 1),
        label(5784, "Adar-II", 30),
        label(5784, "02", 2),
    ] {
        assert_eq!(
            Request::new(Boundary::DateOnly, 1, 0, 0, 1, l)
                .unwrap()
                .resolve(),
            Err(Refusal::InvalidDate)
        );
    }
    let l = label(5784, "Adar-II", 14);
    let run = |count, mask, start, fuel| {
        Request::new(Boundary::DateOnly, count, mask, start, fuel, l.clone())
            .unwrap()
            .resolve()
    };
    assert_eq!(
        *run(2, 2, 0, 2).unwrap().occurrences().as_slice()[0].date(),
        LocalDate::new(2024, 3, 24).unwrap()
    );
    assert_eq!(run(2, 0, 0, 2), Err(Refusal::InvalidDate));
    assert_eq!(run(2, 2, 0, 1), Err(Refusal::Fuel));
    assert_eq!(run(2, 0, 31, 2), Err(Refusal::Window));
    assert!(Request::new(Boundary::DateOnly, 9, 0, 0, 8, l).is_err());
    let foreign = Label::new("hebrew".into(), 1, "Nisan".into(), "unknown".into(), 5784).unwrap();
    assert_eq!(
        Request::new(Boundary::DateOnly, 1, 0, 0, 1, foreign)
            .unwrap()
            .resolve(),
        Err(Refusal::UnsupportedCalendarRules)
    );
}

fn zone(version: &str) -> NamedTimeZone {
    NamedTimeZone::new("America/Vancouver".into(), version.into()).unwrap()
}
fn at(hour: u8, version: &str) -> Boundary {
    Boundary::at_time(LocalTime::new(hour, 30, 0, 0).unwrap(), zone(version)).unwrap()
}
fn ticks(resolution: Resolution) -> u64 {
    let Resolution::Unique(u) = resolution else {
        panic!("expected one instant")
    };
    u.instant().ticks
}

#[test]
fn gap_fold_and_new_rules_preserve_old_evidence() {
    let a = "tzdb/2026a";
    let b = "tzdb/2026b";
    let Resolution::Gap(g) = one(label(2026, "03", 8), at(2, b)) else {
        panic!()
    };
    assert_eq!(g.after().ticks - g.before().ticks, 1);
    let Resolution::Fold(f) = one(label(2026, "11", 1), at(1, a)) else {
        panic!()
    };
    assert_eq!(f.later().ticks - f.earlier().ticks, 3_600_000_000_000);
    assert_eq!(
        ticks(one(label(2026, "11", 1), at(1, b))),
        f.earlier().ticks
    );
    let original = Request::new(at(10, a), 3, 0, 0, 3, label(2025, "12", 15)).unwrap();
    let history = original.resolve().unwrap();
    let bytes = history.clone().into_structured().unwrap();
    let future = Request::new(at(10, b), 2, 0, 1, 2, original.label().clone())
        .unwrap()
        .resolve()
        .unwrap();
    for (old, new) in history.occurrences().as_slice()[1..]
        .iter()
        .zip(future.occurrences().as_slice())
    {
        assert_eq!(old.ordinal(), new.ordinal());
        assert_eq!(old.date(), new.date());
        assert_eq!(
            ticks(old.resolution().clone()) - ticks(new.resolution().clone()),
            3_600_000_000_000
        );
    }
    assert_eq!(history.into_structured().unwrap(), bytes);
    assert_eq!(
        Request::new(at(9, "newest"), 1, 1, 0, 1, label(2026, "01", 1))
            .unwrap()
            .resolve(),
        Err(Refusal::UnsupportedZoneRules)
    );
}

#[test]
fn only_explicit_exclusive_end_uses_next_midnight() {
    let date = label(2024, "02", 29);
    assert_eq!(one(date.clone(), Boundary::DateOnly), Resolution::Floating);
    let z = zone("tzdb/2026b");
    let end = Boundary::end_exclusive(z.clone()).unwrap();
    let midnight = Boundary::at_time(LocalTime::new(0, 0, 0, 0).unwrap(), z).unwrap();
    assert_eq!(one(date, end), one(label(2024, "03", 1), midnight));
}

// Hebcal, Rosh Chodesh Kislev 2045 and Rosh Hashana 2046. In particular
// 5806 is a 384-day leap year. Some host calendars postpone 5807 a day.
#[test]
fn fixed_rules_do_not_inherit_the_hosts_5807_postponement() {
    let resolve = |year, month, day| {
        Request::new(Boundary::DateOnly, 1, 0, 0, 1, label(year, month, day))
            .unwrap()
            .resolve()
    };
    assert_eq!(resolve(5806, "Heshvan", 30), Err(Refusal::InvalidDate));
    for (year, month, expected) in [
        (5806, "Kislev", (2045, 11, 10)),
        (5807, "Tishri", (2046, 10, 1)),
    ] {
        let batch = resolve(year, month, 1).unwrap();
        let date = batch.occurrences().as_slice()[0].date();
        assert_eq!((date.year(), date.month(), date.day()), expected);
    }
}

#[test]
fn outer_bounds_and_missing_conversions_refuse_without_partial_results() {
    let last = Request::new(Boundary::DateOnly, 8, 0, 24, 8, label(2068, "01", 1))
        .unwrap()
        .resolve()
        .unwrap();
    assert_eq!(last.occurrences().as_slice().len(), 8);
    assert_eq!(*last.occurrences().as_slice()[7].ordinal(), 31);
    let overflow = Request::new(Boundary::DateOnly, 2, 0, 0, 2, label(2099, "12", 1)).unwrap();
    assert_eq!(overflow.resolve(), Err(Refusal::OutsideCalendar));
    let far = Request::new(at(12, "tzdb/2026b"), 2, 0, 0, 2, label(2037, "01", 1)).unwrap();
    assert_eq!(far.resolve(), Err(Refusal::OutsideZone));
    let missing = NamedTimeZone::new("Unknown/Zone".into(), "tzdb/2026b".into()).unwrap();
    let missing = Request::new(
        Boundary::end_exclusive(missing).unwrap(),
        1,
        0,
        0,
        1,
        label(2025, "11", 1),
    )
    .unwrap();
    assert_eq!(missing.resolve(), Err(Refusal::UnsupportedZoneRules));
}
