//! Run the externally supplied query through the installed search Gear and
//! collect its actual output. No fixture request source or sink is installed.
use super::host;
use conduit_ai::VectorSearchValue;
use conduit_core::{BaseImplementationId, OfferGeneration, TerminalDisposition};
use conduit_plot::{check_syntax_document, parse_syntax_document, ProfileCatalog, StartupCatalog};
use host::{
    hosted_vector_search::ExactVectorSearchAdapter, StdHost, StdHostComposition, StdHostConfig,
};
use std::collections::BTreeMap;
struct NoWait;
impl host::TimerAdapter for NoWait {
    fn wait(&mut self, _: std::time::Duration) {
        panic!("no timer admitted")
    }
}
use conduit_core::{ConnectionTrack, PortDirection};
use conduit_planner::{ConnectionQueueLimits, ForeBoundaryKey};
use host::{ExternalForeDelivery, ExternalForeInput, ExternalForeOutputAdapter};

const SOURCE: &str = r#"plot query-gallery (
    >> query: retrieval/similarity-query@1
    hits: retrieval/similarity-hits@1 >>
) {
    search: retrieval/vector-search(4096, 16384, 65536, {results})
    query >> search.query
    search.hits >> hits
}
"#;

#[derive(Default)]
struct Output(Option<Vec<u8>>);
impl ExternalForeOutputAdapter for Output {
    fn deliver(&mut self, value: ExternalForeDelivery) -> Result<(), String> {
        if value.track == ConnectionTrack::Payload {
            assert_eq!(value.front_port_id.as_str(), "hits");
            assert!(self.0.is_none());
            self.0 = Some(value.bytes.to_vec());
        }
        Ok(())
    }
}

pub(super) fn search(
    adapter: ExactVectorSearchAdapter,
    query: Vec<u8>,
    maximum_results: u32,
) -> VectorSearchValue<String> {
    PreparedSearch::prepare(adapter, maximum_results).run(query)
}

pub(super) struct PreparedSearch {
    installed: StdHost,
    fragment: conduit_core::PlanFragment,
}

impl PreparedSearch {
    pub(super) fn prepare(adapter: ExactVectorSearchAdapter, maximum_results: u32) -> Self {
        let mut startup = StartupCatalog::new();
        let mut profiles = ProfileCatalog::new();
        conduit_ai::install_vector_search_catalog(&mut startup, &mut profiles).unwrap();
        let checked = check_syntax_document(
            &parse_syntax_document(&SOURCE.replace("{results}", &maximum_results.to_string())),
            &startup,
        )
        .unwrap();
        let authored =
            conduit_plot::expand_canonical_plot_for_authoring(&checked, "query-gallery", &profiles)
                .unwrap();
        let installed = StdHost::new_with_vector_search(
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
        Self {
            installed,
            fragment: plan.fragments[0].clone(),
        }
    }

    pub(super) fn run(&mut self, query: Vec<u8>) -> VectorSearchValue<String> {
        let mut output = Output::default();
        let report = self
            .installed
            .run_external_plot_to(
                self.fragment.clone(),
                &[ExternalForeInput {
                    front_port_id: "query".into(),
                    track: ConnectionTrack::Payload,
                    bytes: query,
                }],
                &mut output,
                &mut Vec::new(),
                &mut NoWait,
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
}
