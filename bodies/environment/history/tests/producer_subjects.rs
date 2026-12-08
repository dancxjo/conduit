#[path = "common/identity.rs"]
mod common;
use conduit_core::{ActivePlayId, BootId, HostId, PlanId, Quantity, Unit};
use conduit_dht11_observation::recording::{
    PreparedRecordingChunk, RecordingContext, RecordingDisposition,
};
use conduit_dht11_observation::{ObservationContract, PreparedObservationQuantityForms};
use conduit_environment_history::{HistoryFaceRefusal, PreparedHistoryFace};
use conduit_face::{Face, FaceBasis};

#[test]
fn two_producer_boots_keep_disjoint_subjects_and_independent_time_domains() {
    let contract = ObservationContract::prepare().unwrap();
    let mut fragments = Vec::new();
    let mut first_generation: Option<String> = None;
    let mut forms = PreparedObservationQuantityForms::prepare(&contract).unwrap();
    for (label, times, temperature, humidity) in [
        ("blue", [1000, 2000, 11000], 20, 50),
        ("yellow", [9000, 9001, 9002], 22, 55),
    ] {
        let host = HostId::from(format!("host/{label}"));
        let boot = BootId::from(format!("boot/{label}"));
        let plan = PlanId::from(format!("plan/{label}"));
        let play = ActivePlayId::from(format!("play/{label}"));
        let context = || RecordingContext {
            host: &host,
            boot: &boot,
            plan: &plan,
            play: &play,
        };
        let subject = format!("history/{label}");
        let mut history =
            PreparedHistoryFace::prepare_for_subject(context(), &contract, 1, &subject).unwrap();
        let temperature_tenths = (temperature * 10_i16).to_le_bytes();
        let humidity_tenths = (humidity * 10_u16).to_le_bytes();
        let observation = forms
            .unpack(&[
                temperature_tenths[0],
                temperature_tenths[1],
                humidity_tenths[0],
                humidity_tenths[1],
            ])
            .unwrap();
        let mut chunk = PreparedRecordingChunk::prepare(context(), &contract).unwrap();
        for ((sequence, time), disposition) in [1, 2, 4].into_iter().zip(times).zip([
            RecordingDisposition::Available,
            RecordingDisposition::Checksum,
            RecordingDisposition::Available,
        ]) {
            chunk
                .append(
                    sequence,
                    time,
                    disposition,
                    (disposition == RecordingDisposition::Available).then_some(observation),
                )
                .unwrap();
        }
        if let Some(foreign) = &first_generation {
            let before = history.recovered();
            assert!(matches!(
                history.read_next(foreign),
                Err(HistoryFaceRefusal::Recording(_))
            ));
            assert_eq!(history.recovered(), before);
        }
        let sealed = chunk.seal().unwrap();
        history.read_next(sealed).unwrap();
        if first_generation.is_none() {
            first_generation = Some(sealed.to_owned());
        }
        fragments.push(
            history
                .series_contribution(
                    common::basis(),
                    conduit_environment_history::HistoryFaceWindow::complete_chunk(),
                )
                .unwrap(),
        );
    }
    let mut first = fragments.remove(0);
    let second = fragments.remove(0);
    first.subjects.extend(second.subjects);
    first.relationships.extend(second.relationships);
    first.properties.extend(second.properties);
    let basis = common::basis();
    let face = Face::new_with_semantics(
        1,
        FaceBasis {
            body_id: None,
            wake_id: None,
            source_document_id: Some("source/two-producer-fixture".into()),
            checked_plot_id: Some(basis.checked_plot_id),
            expanded_plot_id: Some("expanded/two-producer-fixture".into()),
            plan_id: Some(basis.plan_id),
            active_play_id: Some(basis.active_play_id),
            sign_ids: vec![],
        },
        first.subjects,
        first.relationships,
        first.properties,
        vec![],
        vec![],
        vec![],
    )
    .unwrap();
    let original = face.clone();
    for (label, times, temperature, middle_coordinate) in [
        ("blue", [1000, 2000, 11000], 20, 100_000),
        ("yellow", [9000, 9001, 9002], 22, 500_000),
    ] {
        let series = conduit_face::PreparedQuantitySeries::prepare(
            &face,
            &format!("history/{label}/series/temperature"),
            16,
        )
        .unwrap();
        assert_eq!(
            series.producer(),
            [
                format!("host/{label}"),
                format!("boot/{label}"),
                format!("plan/{label}"),
                format!("play/{label}"),
            ]
        );
        assert_eq!(
            series
                .samples()
                .iter()
                .map(|sample| sample.boot_ms)
                .collect::<Vec<_>>(),
            times
        );
        assert_eq!(series.time_millionths(0), Some(0));
        assert_eq!(series.time_millionths(1), Some(middle_coordinate));
        assert_eq!(series.time_millionths(2), Some(1_000_000));
        assert_eq!(
            series.samples()[0].value,
            Some(Quantity::new(temperature, Unit::Celsius))
        );
        assert_eq!(series.samples()[1].value, None);
        assert_eq!(series.samples()[1].unavailable_reason, Some("checksum"));
        assert_eq!(series.samples()[2].gap_before, Some((3, 3)));

        let kelvin = series.project(Some(Unit::Kelvin), 16).unwrap();
        let fahrenheit = series.project(Some(Unit::Fahrenheit), 16).unwrap();
        assert_eq!(kelvin.source_samples, 3);
        assert_eq!((kelvin.unavailable_samples, kelvin.gap_runs), (1, 1));
        assert_eq!(kelvin.points.len(), 2);
        assert_eq!(fahrenheit.points.len(), 2);
        let (expected_kelvin, expected_fahrenheit) = if label == "blue" {
            ("293.15 K", "68 °F")
        } else {
            ("295.15 K", "71.6 °F")
        };
        assert_eq!(kelvin.minimum.as_deref(), Some(expected_kelvin));
        assert_eq!(fahrenheit.minimum.as_deref(), Some(expected_fahrenheit));
        for (left, right) in kelvin.points.iter().zip(&fahrenheit.points) {
            assert_eq!(
                (&left.sequence, &left.boot_ms),
                (&right.sequence, &right.boot_ms)
            );
            assert_eq!(left.time_millionths, right.time_millionths);
        }
    }
    assert_eq!(face, original);
}
#[test]
fn subject_bound_reserves_the_full_u64_sample_suffix_before_preparation() {
    let contract = ObservationContract::prepare().unwrap();
    for subject in [
        String::new(),
        "x".repeat(conduit_face::MAX_FACE_ID_BYTES - 27),
    ] {
        assert!(matches!(
            PreparedHistoryFace::prepare_for_subject(common::context(), &contract, 1, &subject),
            Err(HistoryFaceRefusal::Subject)
        ));
    }
    assert!(PreparedHistoryFace::prepare_for_subject(
        common::context(),
        &contract,
        1,
        &"x".repeat(conduit_face::MAX_FACE_ID_BYTES - 28)
    )
    .is_ok());
}
