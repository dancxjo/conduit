//! Synthetic evidence only. No capture, model, gallery or participant data.
#[path = "../../../../plots/live-conversation/proof/familiarity.rs"]
mod proof;
fn display_policy() -> impl FnMut(&[(&str, u64)]) -> bool {
    let program = super::program(
        include_str!("../../../../plots/live-conversation/familiarity-display.conduit"),
        "familiarity-display",
    );
    proof::display(program)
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
