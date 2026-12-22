//! Run the externally supplied query through the installed search Gear and
//! collect its actual output. No fixture request source or sink is installed.
use super::*;
use crate::{ExternalForeDelivery, ExternalForeInput, ExternalForeOutputAdapter};
use conduit_core::{ConnectionTrack, PortDirection};
use conduit_planner::{ConnectionQueueLimits, ForeBoundaryKey};

const SOURCE: &str = r#"plot query-gallery (
    >> query: retrieval/similarity-query@1
    hits: retrieval/similarity-hits@1 >>
) {
    search: retrieval/vector-search(4096, 16384, 65536, 24)
    query >> search.query
    search.hits >> hits
}
"#;

#[derive(Default)]
struct Output(Option<Vec<u8>>);
impl ExternalForeOutputAdapter for Output {
    fn deliver(&mut self, value: ExternalForeDelivery) -> Result<(), String> {
        if value.track == ConnectionTrack::Payload {
            assert!(self.0.is_none());
            self.0 = Some(value.bytes.to_vec());
        }
        Ok(())
    }
}

pub(super) fn search(
    adapter: ExactVectorSearchAdapter,
    query: Vec<u8>,
) -> VectorSearchValue<String> {
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    conduit_ai::install_vector_search_catalog(&mut startup, &mut profiles).unwrap();
    let checked = check_syntax_document(&parse_syntax_document(SOURCE), &startup).unwrap();
    let authored =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, "query-gallery", &profiles)
            .unwrap();
    let mut installed = StdHost::new_with_vector_search(
        StdHostConfig {
            host_id: "host/gallery".into(),
            boot_id: "boot/gallery".into(),
            offer_generation: OfferGeneration(1),
        },
        StdHostComposition::minimal(),
        Box::new(adapter),
    )
    .unwrap();
    let hosts = [installed.advertisement().clone()];
    let placements =
        conduit_planner::default_expanded_placements(&authored.expanded, &hosts).unwrap();
    let boundaries = [
        (PortDirection::Input, "query", 4096),
        (PortDirection::Output, "hits", 16384),
    ]
    .into_iter()
    .map(|(direction, name, byte_capacity)| {
        (
            ForeBoundaryKey {
                direction,
                front_port_id: name.into(),
                track: ConnectionTrack::Payload,
            },
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity,
            },
        )
    })
    .collect();
    let plan = conduit_planner::plan_expanded_authoring_with_options(
        &authored,
        &hosts,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        conduit_planner::PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 16384,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundaries,
    )
    .unwrap();
    assert!(conduit_core::verify_plan(&plan));
    let mut output = Output::default();
    let report = installed
        .run_external_plot_to(
            plan.fragments[0].clone(),
            &[ExternalForeInput {
                front_port_id: "query".into(),
                track: ConnectionTrack::Payload,
                bytes: query,
            }],
            &mut output,
            &mut Vec::new(),
            &mut RecordingTimer { waits: Vec::new() },
        )
        .unwrap();
    assert!(matches!(
        report.observations.last().map(|item| &item.kind),
        Some(conduit_core::ObservationKind::PlanTerminal {
            disposition: TerminalDisposition::Completed
        })
    ));
    serde_json::from_slice(&output.0.unwrap()).unwrap()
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
    let mut eligible = |hits: &[proof::RankedSample], current, consent, minimum| {
        let state = rank(expected as u64, hits);
        let visible = display(&[
            ("result_generation", read(&state, "generation")),
            ("gallery_generation", current),
            ("consent_current", consent),
            ("score", read(&state, "score")),
            ("separation", read(&state, "separation")),
            ("minimum_separation", minimum),
            ("comparison_complete", read(&state, "comparison_complete")),
        ]);
        (read(&state, "winner"), read(&state, "separation"), visible)
    };
    assert_eq!(eligible(&samples, generation, 1, 3), (7, 3, true));
    assert!(!eligible(&samples, generation, 1, 4).2);
    assert!(!eligible(&samples, generation + 1, 1, 3).2);
    assert!(!eligible(&samples, generation, 0, 3).2);
    assert!(!eligible(&incomplete, generation, 1, 3).2);
}
