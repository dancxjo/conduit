//! Shared source/model preparation; individual contracts use different subsets.
#![allow(dead_code)]
use conduit_ai::model_infer_catalog::*;
use conduit_ai::*;
use conduit_core::*;
use conduit_data::NamedTensorBundle;
use conduit_plot::rust_binding::NativeRustBinding;
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ProfileCatalog, StartupCatalog,
};
use conduit_std_host::{
    ExternalForeDelivery, ExternalForeOutputAdapter, StdHost, StdHostComposition, StdHostConfig,
    TimerAdapter,
};
use std::{collections::BTreeMap, time::Duration};
mod linear;
#[allow(unused_imports)] // Some test binaries use only the Host and Plan helpers.
pub use linear::*;
pub struct NoTimer;
impl TimerAdapter for NoTimer {
    fn wait(&mut self, _: Duration) {
        panic!("no timer is required");
    }
}
#[derive(Default)]
pub struct Outputs(pub Vec<NamedTensorBundle>);
impl ExternalForeOutputAdapter for Outputs {
    fn deliver(&mut self, value: ExternalForeDelivery) -> Result<(), String> {
        if value.track == ConnectionTrack::Payload {
            self.0
                .push(NamedTensorBundle::decode(&value.bytes).map_err(|e| format!("{e:?}"))?);
        }
        Ok(())
    }
}
pub fn host_plan(
    source: &str,
    prepare: impl FnOnce(
        ModelSignature,
    ) -> Box<dyn conduit_std_host::hosted_model_work::HostedModelWorkAdapter>,
) -> (StdHost, Plan) {
    let (host, plan, _) = host_plan_and_expansion(source, prepare);
    (host, plan)
}

pub fn host_plan_and_expansion(
    source: &str,
    prepare: impl FnOnce(
        ModelSignature,
    ) -> Box<dyn conduit_std_host::hosted_model_work::HostedModelWorkAdapter>,
) -> (StdHost, Plan, conduit_plot::ExpandedCanonicalPlot) {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    install_model_infer_catalog(&mut startup, &mut profile).unwrap();
    let syntax = parse_syntax_document(source);
    let checked = check_syntax_document(&syntax, &startup)
        .map_err(|e| format!("{}: {}", e.code, e.message))
        .unwrap();
    let authored = expand_canonical_plot_for_authoring(&checked, "linear-model", &profile).unwrap();
    let signature = configured_model_signature(&authored.expanded.gears[0].configuration).unwrap();
    let adapter = prepare(signature);
    let host = StdHost::new_with_model_work(
        StdHostConfig {
            host_id: "model-infer-host".into(),
            boot_id: "model-infer-boot".into(),
            offer_generation: OfferGeneration(1),
        },
        StdHostComposition::minimal(),
        adapter,
    )
    .unwrap();
    let hosts = [host.advertisement().clone()];
    let placements =
        conduit_planner::default_expanded_placements(&authored.expanded, &hosts).unwrap();
    let boundaries = [
        (PortDirection::Input, "inputs"),
        (PortDirection::Output, "outputs"),
    ]
    .into_iter()
    .map(|(direction, port)| {
        (
            conduit_planner::ForeBoundaryKey {
                direction,
                front_port_id: port.into(),
                track: ConnectionTrack::Payload,
            },
            conduit_planner::ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: 262144,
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
            connection_byte_capacity: 262144,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundaries,
    )
    .unwrap();
    assert!(verify_plan(&plan));
    (host, plan, authored.expanded)
}
