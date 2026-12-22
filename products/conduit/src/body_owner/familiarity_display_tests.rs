//! Synthetic evidence only. No capture, model, gallery or participant data.
use conduit_core::{
    encode_count, StructuredFieldValue, StructuredInfoTypeShape, StructuredInfoValue,
};
use conduit_plot::PreparedPortableExpressionEvaluator;

fn display_policy() -> impl FnMut(&[(&str, u64)]) -> bool {
    let program = super::program(
        include_str!("../../../../plots/live-conversation/familiarity-display.conduit"),
        "familiarity-display",
    );
    let mut evaluator = PreparedPortableExpressionEvaluator::new(&program).unwrap();
    move |changes| {
        let StructuredInfoTypeShape::Record { fields, .. } = program.input_type.shape() else {
            panic!("expected evidence record")
        };
        let values = fields
            .iter()
            .map(|field| {
                let default = match field.name() {
                    "result_generation" | "gallery_generation" => 7,
                    "score" | "minimum_score" => 80,
                    "separation" | "minimum_separation" => 9,
                    _ => 1,
                };
                let value = changes
                    .iter()
                    .find(|(key, _)| *key == field.name())
                    .map_or(default, |(_, v)| *v);
                let bytes = if field.value_type() == &program.output_type {
                    vec![u8::try_from(value).unwrap()]
                } else {
                    encode_count(value).to_vec()
                };
                let leaf = StructuredInfoValue::leaf(field.value_type().clone(), bytes).unwrap();
                StructuredFieldValue::new(field.name(), leaf).unwrap()
            })
            .collect();
        let bytes = StructuredInfoValue::record(program.input_type.clone(), values)
            .unwrap()
            .canonical_bytes()
            .unwrap();
        evaluator.evaluate(&bytes).unwrap() == [1]
    }
}

#[test]
fn private_name_requires_current_distinct_supported_evidence() {
    let mut eligible = display_policy();
    assert!(eligible(&[]));
    for gate in [
        "private_view",
        "consent_current",
        "confirmed_binding",
        "same_utterance",
        "single_external_speaker",
        "quality_passed",
        "compatible_calibration",
        "comparison_complete",
    ] {
        assert!(!eligible(&[(gate, 0), ("score", 100)]), "{gate}");
    }
    for change in [
        ("result_generation", 6),
        ("gallery_generation", 8),
        ("score", 79),
        ("minimum_score", 81),
        ("separation", 8),
        ("minimum_separation", 10),
    ] {
        assert!(!eligible(&[change]), "{change:?}");
    }
    assert!(!eligible(&[("separation", 0), ("minimum_separation", 0)]));
    assert!(eligible(&[("score", 79), ("minimum_score", 79)]));
}

#[path = "familiarity_ranking_tests.rs"]
mod ranking;
