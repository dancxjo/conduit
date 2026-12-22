#[path = "../../../../plots/live-conversation/proof/query.rs"]
mod query;

#[test]
fn complete_search_waits_for_the_exact_current_consent_snapshot() {
    let program = super::program(
        include_str!("../../../../plots/live-conversation/familiarity-query.conduit"),
        "familiarity-query",
    );
    for revision in [0, 1, 7, u64::MAX] {
        assert!(query::evaluate(&program, true, revision, revision, 1, 2));
        assert!(!query::evaluate(&program, true, revision, revision, 0, 2));
        assert!(!query::evaluate(&program, true, revision, revision, 1, 0));
        assert!(!query::evaluate(&program, false, revision, revision, 1, 2));
    }
    for (consent, indexed) in [(6, 5), (5, 6), (0, u64::MAX), (u64::MAX, 0)] {
        assert!(!query::evaluate(&program, true, consent, indexed, 1, 2));
    }
}
