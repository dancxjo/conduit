mod common;
use common::*;
use conduit_core::Quantity;
use conduit_environment_face::{contribution, SensorStatus, SUBJECT};
use conduit_environment_history::HistoryFaceWindow;
use conduit_face::{Face, FaceBasis, PreparedQuantitySeries};
use conduit_seven_segment_mask::{
    render, MaskDisposition, PreparedEnvironmentFace, SevenSegmentLook, SevenSegmentSelection,
};
#[test]
fn recording_and_current_reading_share_one_face_across_shared_series_and_seven_segment() {
    let mut history = prepared(2);
    history
        .read_next(&chunk(&[
            (1, 1000, true),
            (2, 2000, false),
            (4, 11000, true),
        ]))
        .unwrap();
    let mut fragment = history
        .series_contribution(basis(), HistoryFaceWindow::complete_chunk())
        .unwrap();
    let current = contribution(
        Some(Quantity::parse_plot_literal("19.8°C").unwrap()),
        Some(Quantity::parse_plot_literal("59%").unwrap()),
        true,
        SensorStatus::Available,
        basis(),
    )
    .unwrap();
    fragment.subjects.extend(current.subjects);
    fragment.properties.extend(current.properties);
    let face = Face::new_with_semantics(
        7,
        FaceBasis {
            body_id: None,
            wake_id: None,
            source_document_id: Some("source/history-proof".into()),
            checked_plot_id: Some(basis().checked_plot_id),
            expanded_plot_id: Some("expanded/history-proof".into()),
            plan_id: Some(basis().plan_id),
            active_play_id: Some(basis().active_play_id),
            sign_ids: vec![],
        },
        fragment.subjects,
        fragment.relationships,
        fragment.properties,
        vec![],
        vec![],
        vec![],
    )
    .unwrap();
    let original = face.clone();
    for (field, expected) in [("temperature", "19.8°C"), ("relative-humidity", "59%")] {
        let series = PreparedQuantitySeries::prepare(
            &face,
            &format!("environment-history/series/{field}"),
            64,
        )
        .unwrap();
        assert_eq!(series.samples().len(), 3);
        assert_eq!(
            series.samples()[0].value,
            Some(Quantity::parse_plot_literal(expected).unwrap())
        );
        assert_eq!(series.samples()[1].value, None);
        assert_eq!(series.samples()[1].unavailable_reason, Some("checksum"));
        assert_eq!(series.samples()[2].gap_before, Some((3, 3)));
        assert_eq!(series.time_millionths(1), Some(100_000));
        let projected = series.project(None, 16).unwrap();
        assert_eq!(projected.points.len(), 2);
        assert_eq!(projected.unavailable_samples, 1);
        assert_eq!(projected.gap_runs, 1);
    }
    let current = PreparedEnvironmentFace::prepare(&face, SUBJECT).unwrap();
    let seven = render(
        &current,
        SevenSegmentSelection::Temperature,
        &SevenSegmentLook::fahrenheit(),
    );
    assert_eq!(
        seven.disposition,
        MaskDisposition::Temperature { decimal_places: 1 }
    );
    assert_eq!(face, original); // both shared-series and seven-segment interpretations leave semantic quantities intact
}
