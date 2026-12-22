use super::*;
use crate as host;
#[path = "../../tests/common/gallery_search.rs"]
mod installed_search;
pub(super) fn search(
    adapter: ExactVectorSearchAdapter,
    query: Vec<u8>,
) -> VectorSearchValue<String> {
    installed_search::search(adapter, query, super::contract().bounds.maximum_results)
}
#[path = "../../../../plots/live-conversation/proof/familiarity.rs"]
mod proof;

fn expression(source: &str, entry: &str) -> conduit_plot::PortableExpressionProgram {
    let checked =
        check_syntax_document(&parse_syntax_document(source), &StartupCatalog::new()).unwrap();
    let plan =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, entry, &ProfileCatalog::new())
            .unwrap();
    let [gear] = plan.expanded.gears.as_slice() else {
        panic!()
    };
    let conduit_core::ConfigurationValue::Text(hex) = &gear
        .configuration
        .iter()
        .find(|field| field.key == "program")
        .unwrap()
        .value
    else {
        panic!()
    };
    conduit_plot::PortableExpressionProgram::from_canonical_hex(hex).unwrap()
}

/// These synthetic unit vectors differ by sign flips, so all cosines are
/// exact multiples of 1/128. No learned threshold or identity is implied.
pub(super) fn verify_margin(
    result: &VectorSearchValue<String>,
    partial: &VectorSearchValue<String>,
    generation: u64,
    expected: usize,
) {
    use proof::read;
    let mut rank = proof::ranker(
        expression(
            include_str!("../../../../plots/live-conversation/familiarity-ranking.conduit"),
            "familiarity-ranking",
        ),
        generation,
    );
    let mut display = proof::display(expression(
        include_str!("../../../../plots/live-conversation/familiarity-display.conduit"),
        "familiarity-display",
    ));
    let samples = |result: &VectorSearchValue<String>| {
        result
            .hits
            .iter()
            .map(|hit| {
                let score = hit.score.value() * 128.0;
                assert!(score >= 0.0 && score.fract() == 0.0);
                let slot = hit
                    .value
                    .strip_prefix("slot/")
                    .unwrap()
                    .parse::<u64>()
                    .unwrap();
                (
                    u64::from(hit.rank),
                    hit.index_generation,
                    slot,
                    score as u64,
                )
            })
            .collect::<Vec<_>>()
    };
    let incomplete = samples(partial);
    let samples = samples(result);
    let mut eligible = |hits: &[proof::RankedSample], current, consent, minimum, slot, revision| {
        let state = rank(expected as u64, hits);
        let visible = display(&[
            ("result_generation", read(&state, "generation")),
            ("gallery_generation", current),
            ("consent_current", consent),
            ("result_consent_revision", 4),
            ("current_consent_revision", revision),
            ("winner_slot", read(&state, "winner")),
            ("binding_slot", slot),
            ("binding_revision", 9),
            ("current_binding_revision", 9),
            ("score", read(&state, "score")),
            ("separation", read(&state, "separation")),
            ("minimum_separation", minimum),
            ("comparison_complete", read(&state, "comparison_complete")),
        ]);
        (read(&state, "winner"), read(&state, "separation"), visible)
    };
    assert_eq!(eligible(&samples, generation, 1, 3, 7, 4), (7, 3, true));
    assert!(!eligible(&samples, generation, 1, 4, 7, 4).2);
    assert!(!eligible(&samples, generation + 1, 1, 3, 7, 4).2);
    assert!(!eligible(&samples, generation, 0, 3, 7, 5).2);
    // Same search, same gallery. A new grant cannot revive the old result.
    assert!(!eligible(&samples, generation, 1, 3, 7, 6).2);
    assert!(!eligible(&samples, generation, 1, 3, 6, 4).2);
    assert!(!eligible(&incomplete, generation, 1, 3, 7, 4).2);
    gallery_face::verify(
        eligible(&samples, generation, 1, 3, 7, 4).2,
        eligible(&samples, generation, 0, 3, 7, 5).2,
        eligible(&samples, generation, 1, 3, 6, 4).2,
    );
}

#[path = "vector_gallery_face.rs"]
mod gallery_face;
