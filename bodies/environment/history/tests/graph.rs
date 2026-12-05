//! Application recording interpretation through shared quantity-series contracts.
mod common;
use conduit_environment_history::HistoryFaceWindow;
use conduit_face::{Face, FacePropertyValue as V, PreparedQuantitySeries};
const CHANNEL: &str = "environment-history/series/temperature";
fn face() -> Face {
    let mut history = common::prepared(1);
    history
        .read_next(&common::chunk(&[
            (1, 100, true),
            (2, 200, false),
            (5, 1100, true),
        ]))
        .unwrap();
    common::face(
        history
            .series_contribution(common::basis(), HistoryFaceWindow::complete_chunk())
            .unwrap(),
    )
}
#[test]
fn shared_plot_uses_producer_time_and_keeps_failure_gap_and_exact_units() {
    let face = face();
    let original = face.clone();
    let series = PreparedQuantitySeries::prepare(&face, CHANNEL, 64).unwrap();
    assert_eq!(
        (0..3)
            .map(|i| series.time_millionths(i).unwrap())
            .collect::<Vec<_>>(),
        [0, 100_000, 1_000_000]
    );
    assert_eq!(series.samples()[1].value, None);
    assert_eq!(series.samples()[1].unavailable_reason, Some("checksum"));
    assert_eq!(series.samples()[2].gap_before, Some((3, 4)));
    assert_eq!(
        series.samples()[0].value,
        Some(conduit_core::Quantity::parse_plot_literal("19.8°C").unwrap())
    );
    let projected = series.project(None, 16).unwrap();
    assert_eq!(projected.points.len(), 2);
    assert_eq!(projected.unavailable_samples, 1);
    assert_eq!(projected.gap_runs, 1);
    assert_eq!(face, original);
}
#[test]
fn shared_interpreter_refuses_foreign_stale_duplicate_and_undersized_admission() {
    let mut face = face();
    assert!(PreparedQuantitySeries::prepare(&face, "other", 64).is_err());
    assert!(PreparedQuantitySeries::prepare(&face, CHANNEL, 1).is_err());
    face.revision += 1;
    assert!(PreparedQuantitySeries::prepare(&face, CHANNEL, 64).is_err());
    face.reseal_prepared().unwrap();
    let property = face
        .properties
        .iter()
        .find(|p| p.subject == CHANNEL && p.name == "series-source")
        .unwrap()
        .clone();
    face.properties.push(property);
    face.reseal_prepared().unwrap();
    assert!(PreparedQuantitySeries::prepare(&face, CHANNEL, 64).is_err());
}
#[test]
fn shared_interpreter_preserves_chronology_and_refuses_false_availability() {
    let mut face = face();
    face.relationships.reverse();
    face.reseal_prepared().unwrap();
    let series = PreparedQuantitySeries::prepare(&face, CHANNEL, 64).unwrap();
    assert_eq!(
        series
            .samples()
            .iter()
            .map(|s| s.sequence)
            .collect::<Vec<_>>(),
        [1, 2, 5]
    );
    let failed = series.samples()[1].subject.to_string();
    drop(series);
    face.properties
        .iter_mut()
        .find(|p| p.subject == failed && p.name == "series-available")
        .unwrap()
        .value = V::Flag(true);
    face.reseal_prepared().unwrap();
    assert!(PreparedQuantitySeries::prepare(&face, CHANNEL, 64).is_err());
}
