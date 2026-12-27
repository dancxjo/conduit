//! Ordinary checked direct browser Tour. This is a local simulation (one
//! authored sample), not retained Body authorization or physical acquisition.
use super::*;
use conduit_core::{StructuredInfoValue, StructuredInfoValueShape};

const HISTORY: &str = r#"plot simulated-humidity {
 literal: scalar/literal(650000)
 map: math/map-quantity(0, 1000000, 0, 100, 1, %, "refuse", "exact")
 policy: data/measurement-window-profile(capacity = 2, minimum = 0%, maximum = 100%, clock-basis = "simulation", when-full = "reject")
 observe: data/measurement-observation(clock-basis = "simulation")
 lift: flow/singleton()
 retain: data/measurement-count-window
 project: data/measurement-plot(points = 2, when-full = "evenly-spaced")
 history: face/measurement-plot("Simulated humidity history")
 literal.value >> map.in
 map.out >> observe.quantity
 observe.measurement >> lift.value
 lift.flow >> retain.measurement
 policy.profile >> retain.profile
 retain.window >> project.window
 project.series >> history.series
}."#;
fn prepare(source: &str) -> Result<(TourSession, TourHostEffect), String> {
    TourSession::prepare_with_profile(
        "browser/simulated-humidity",
        "boot/simulated-humidity",
        source,
        1,
        MorseRealization::Direct,
        crate::installed_browser::FaceProfile::Quantity,
    )
}

#[test]
fn ordinary_authored_quantity_reaches_measured_history_with_exact_closing_flow_and_profile() {
    let source=HISTORY.replace(" literal.value >> map.in", " wrap: structured-info/wrap-quantity\n quantity: face/quantity(\"Simulated humidity\")\n map.out >> wrap.in\n wrap.out >> quantity.input\n literal.value >> map.in");
    let (mut session, effect) = prepare(&source).unwrap();
    let plan = &session.fragments[0];
    for (kind, implementation) in [
        (
            conduit_data::MEASUREMENT_WINDOW_PROFILE_KIND,
            "browser/kernel-measurement-window-profile@1",
        ),
        (
            conduit_semantic_catalog::FLOW_SINGLETON_KIND,
            "browser/kernel-measurement-sample-singleton@1",
        ),
        (
            conduit_data::MEASUREMENT_COUNT_WINDOW_KIND,
            "browser/kernel-measurement-window@2",
        ),
    ] {
        let gear = plan
            .placements
            .iter()
            .find(|gear| gear.kind_id.as_str() == kind)
            .unwrap();
        assert_eq!(gear.implementation_id.as_str(), implementation);
        assert!(gear.resources.iter().any(|binding| binding.pool_id.as_str()
            == "browser/runtime-memory"
            && binding.units > 0));
    }
    let receipt_plan = plan.plan_id.as_str().to_string();
    let active = session.active_play_id.as_str().to_string();
    let mut quantity = false;
    let mut history = false;
    let mut progress = TourProgress::Effect(Box::new(effect));
    for _ in 0..2 {
        let TourProgress::Effect(effect) = progress else {
            panic!("expected two actual admitted manifestations")
        };
        let TourHostEffect::Manifestation(effect) = *effect else {
            panic!("simulated source must not request physical effects")
        };
        assert_eq!(effect.plan_id, receipt_plan);
        assert_eq!(effect.active_play_id, active);
        match effect.face_kind.as_str() {
            conduit_semantic_catalog::QUANTITY_FACE_KIND => {
                assert!(!quantity);
                assert_eq!(effect.text.as_deref(), Some("65 %"));
                eprintln!(
                    "actual quantity Face: plan={} play={} label={:?} value={:?}",
                    receipt_plan, active, effect.data_label, effect.text
                );
                quantity = true;
            }
            conduit_data::MEASUREMENT_PLOT_FACE_KIND => {
                assert!(!history);
                assert_eq!(effect.text.as_deref(), Some("plot 1 samples · 0 omitted"));
                assert_eq!(
                    effect.data_label.as_deref(),
                    Some("Simulated humidity history")
                );
                // Decode actual Face's exact canonical value, not a substitute
                // fixture or a separately computed reference chart.
                let engine::BrowserHostEffect::Manifestation(manifestation) =
                    &session.pending[0].effect
                else {
                    panic!("retained real manifestation")
                };
                let value =
                    StructuredInfoValue::from_canonical_bytes(&manifestation.canonical_value)
                        .unwrap();
                assert_eq!(
                    value.value_type(),
                    &conduit_data::measurement_plot_series_type()
                );
                let StructuredInfoValueShape::Leaf(payload) = value.shape() else {
                    panic!("exact series leaf")
                };
                let series = conduit_data::decode_measurement_plot_series(payload).unwrap();
                assert_eq!(series.source_samples(), 1);
                assert_eq!(series.omitted_samples(), 0);
                assert_eq!(*series.point(0).unwrap().value_millionths(), 650_000);
                eprintln!("actual history Face: plan={} play={} samples={} omitted={} source_index={} time_millionths={} value_millionths={}", receipt_plan, active, series.source_samples(),series.omitted_samples(),series.point(0).unwrap().source_index(),series.point(0).unwrap().time_millionths(),series.point(0).unwrap().value_millionths());
                history = true;
            }
            other => panic!("unexpected manifestation {other}"),
        }
        progress = session
            .complete_effect(
                &effect.active_play_id,
                &effect.placement_id,
                effect.observation_sequence,
                None,
            )
            .unwrap();
    }
    assert!(quantity && history);
    let TourProgress::Receipt(receipt) = progress else {
        panic!("finite singleton Flow must close normally")
    };
    assert_eq!(receipt.disposition, "completed");
    assert_eq!(receipt.active_play_id, active);
    assert_eq!(receipt.manifestation_completions, 2);
    assert!(session.pending.is_empty());
    eprintln!(
        "actual terminal: {}",
        serde_json::to_string(&receipt).unwrap()
    );
    // Default membership inventory does not acquire either scoped offer.
    let ordinary = crate::installed_browser::membership_advertisement(
        "browser/ordinary".into(),
        "boot/ordinary".into(),
    );
    assert!(!ordinary.capabilities.iter().any(|offer| matches!(
        offer.kind_id.as_str(),
        conduit_data::MEASUREMENT_WINDOW_PROFILE_KIND
            | conduit_semantic_catalog::FLOW_SINGLETON_KIND
    )));
}

#[test]
fn authored_history_without_exact_profile_or_closing_typed_flow_refuses() {
    // Same history-only source used by every changed case must actually Play.
    let (mut valid, effect) = prepare(HISTORY).unwrap();
    let TourHostEffect::Manifestation(effect) = effect else {
        panic!("expected real history manifestation")
    };
    assert_eq!(effect.text.as_deref(), Some("plot 1 samples · 0 omitted"));
    let progress = valid
        .complete_effect(
            &effect.active_play_id,
            &effect.placement_id,
            effect.observation_sequence,
            None,
        )
        .unwrap();
    assert!(
        matches!(progress,TourProgress::Receipt(receipt) if receipt.disposition=="completed" && receipt.manifestation_completions==1)
    );
    for (case, source) in [
        ("capacity", HISTORY.replace("capacity = 2", "capacity = 0")),
        (
            "unit",
            HISTORY.replace(
                "minimum = 0%, maximum = 100%",
                "minimum = 0°C, maximum = 100°C",
            ),
        ),
        (
            "missing",
            HISTORY.replace("policy.profile >> retain.profile", ""),
        ),
        (
            "temporal",
            HISTORY.replace(
                "lift.flow >> retain.measurement",
                "observe.measurement >> retain.measurement",
            ),
        ),
        (
            "clock",
            HISTORY.replace(
                "clock-basis = \"simulation\", when-full",
                "clock-basis = \"foreign\", when-full",
            ),
        ),
        ("range", HISTORY.replace("maximum = 100%", "maximum = 40%")),
    ] {
        let error = prepare(&source)
            .err()
            .expect("invalid, missing, mismatched or nonclosing history must never manifest");
        // Compare the actual failure from the owning stage. Unit/clock/range
        // details are owned by the existing measurement-window Back; missing
        // profile is its distinct initialization failure. Source errors retain
        // their checked compiler code and value-versus-closing-Flow meaning.
        match case {
            "capacity" => assert!(error.contains("CND-FRM-040") && error.contains("'capacity'")),
            "temporal" => assert!(
                error.contains("CND-FRM-045")
                    && error.contains("value -> sink")
                    && error.contains("flow-closing")
            ),
            "unit" => assert_eq!(
                error,
                "BackFailed(Failure { code: InvalidInput, detail: 14 })"
            ),
            "missing" => assert_eq!(
                error,
                "BackFailed(Failure { code: InvalidInput, detail: 34 })"
            ),
            "clock" => assert_eq!(
                error,
                "BackFailed(Failure { code: InvalidInput, detail: 17 })"
            ),
            "range" => assert_eq!(
                error,
                "BackFailed(Failure { code: InvalidInput, detail: 19 })"
            ),
            _ => unreachable!("exact refusal case"),
        }
        eprintln!("actual refusal [{case}]: {error}");
    }
}
