//! Run an unrelated text Plot while the speech Play owns a pending Host Call.
use conduit_core::{port_id, BaseImplementationId, ConnectionTrack, PortDirection};
use conduit_planner::{
    default_expanded_placements, plan_expanded_authoring_with_options, ConnectionQueueLimits,
    ForeBoundaryKey, PlanningOptions,
};
use conduit_std_host::{
    ExternalForeDelivery, ExternalForeInput, ExternalForeOutputAdapter, StdHost, ThreadTimer,
};
use std::collections::BTreeMap;

#[derive(Default)]
struct Output(Vec<ExternalForeDelivery>);

impl ExternalForeOutputAdapter for Output {
    fn deliver(&mut self, value: ExternalForeDelivery) -> Result<(), String> {
        self.0.push(value);
        Ok(())
    }
}

pub(in crate::commands::pete_std_cognition) fn run(
    host: &mut StdHost,
    speech_play: &str,
    pending_call: &str,
) {
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profile = conduit_plot::ProfileCatalog::new();
    conduit_semantic_catalog::install_text_pipeline_catalogs(&mut startup, &mut profile).unwrap();
    let source = r#"plot independent (
 >> text: Text
 upper: Text >>
) {
 operation: text/upper
 text >> operation.source
 operation.text >> upper
}
"#;
    let checked =
        conduit_plot::check_syntax_document(&conduit_plot::parse_syntax_document(source), &startup)
            .unwrap();
    let authoring =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, "independent", &profile)
            .unwrap();
    let advertisements = [host.advertisement().clone()];
    let placements = default_expanded_placements(&authoring.expanded, &advertisements).unwrap();
    let boundaries = [
        (PortDirection::Input, "text"),
        (PortDirection::Output, "upper"),
    ]
    .into_iter()
    .map(|(direction, port)| {
        (
            ForeBoundaryKey {
                direction,
                front_port_id: port_id(port),
                track: ConnectionTrack::Payload,
            },
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: 64,
            },
        )
    })
    .collect();
    let plan = plan_expanded_authoring_with_options(
        &authoring,
        &advertisements,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 64,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundaries,
    )
    .unwrap();
    let [fragment] = plan.fragments.as_slice() else {
        panic!("expected one independently admitted text fragment");
    };
    let mut observed = Output::default();
    let report = host
        .run_external_plot_to(
            fragment.clone(),
            &[ExternalForeInput {
                front_port_id: port_id("text"),
                track: ConnectionTrack::Payload,
                bytes: b"independent plot".to_vec(),
            }],
            &mut observed,
            &mut Vec::new(),
            &mut ThreadTimer,
        )
        .unwrap();
    assert!(report.speech_recognition.is_empty());
    let kernel = report.kernel.unwrap();
    assert_ne!(kernel.active_play_id.as_str(), speech_play);
    assert_eq!(observed.0.len(), 1);
    assert_eq!(observed.0[0].bytes, b"INDEPENDENT PLOT");
    println!(
        "Plan {} Play {} completed its text result while speech Play {} awaited {pending_call}",
        fragment.plan_id.as_str(),
        kernel.active_play_id.as_str(),
        speech_play,
    );
}
