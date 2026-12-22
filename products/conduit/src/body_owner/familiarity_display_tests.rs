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
        "current_manifest",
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
        ("result_consent_revision", 2),
        ("current_consent_revision", 2),
        ("winner_slot", 0),
        ("binding_slot", 0),
        ("binding_revision", 2),
        ("current_binding_revision", 2),
        ("result_generation", 6),
        ("gallery_generation", 8),
        ("score", 79),
        ("minimum_score", 81),
        ("separation", 8),
        ("minimum_separation", 10),
    ] {
        assert!(!eligible(&[change]), "{change:?}");
    }
    // No gallery rewrite between withdrawal, regrant and correction.
    let project = |consent, result, current, binding, latest| {
        [
            ("consent_current", consent),
            ("result_consent_revision", result),
            ("current_consent_revision", current),
            ("binding_revision", binding),
            ("current_binding_revision", latest),
            ("winner_slot", 0),
            ("binding_slot", 0),
            ("score", 100),
        ]
    };
    assert!(eligible(&project(1, 5, 5, 3, 3)));
    assert!(!eligible(&project(0, 5, 6, 3, 3)));
    assert!(!eligible(&project(1, 5, 7, 3, 3)));
    assert!(!eligible(&project(1, 7, 7, 3, 4)));
    assert!(eligible(&project(1, 7, 7, 4, 4)));
    assert!(!eligible(&[("separation", 0), ("minimum_separation", 0)]));
    assert!(eligible(&[("score", 79), ("minimum_score", 79)]));
}

#[path = "familiarity_ranking_tests.rs"]
mod ranking;
