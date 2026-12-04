//! Checked Source planning and actual Body/Wake/BodyPlan admission. Host offers
//! must come from the selected IMAGE initializer; this helper adds no offers.
use super::source::{Compiled, SEED_BYTES};
use conduit_body::{Body, BodyPlanningSession, BodyPlotPlan, ResidentPlot};
use conduit_core::*;
use conduit_std_host::json_snapshot_file::SelectedJsonSnapshotResidence;
use std::collections::BTreeMap;
pub fn plan(
    compiled: &Compiled,
    host: &HostAdvertisement,
    selection: Option<&SelectedJsonSnapshotResidence>,
) -> Plan {
    let hosts = std::slice::from_ref(host);
    let placements =
        conduit_planner::default_expanded_placements(&compiled.plot.expanded, hosts).unwrap();
    let optional_kind = compiled.value_type.profile().unwrap().value_kind().clone();
    let mut connections = BTreeMap::new();
    for cord in &compiled.plot.expanded.connections {
        let gear = compiled
            .plot
            .expanded
            .gears
            .iter()
            .find(|g| g.gear_id == cord.source_gear_id)
            .unwrap();
        let port = gear
            .outputs
            .iter()
            .find(|p| p.port_id == cord.source_port_id)
            .unwrap();
        let maximum = if cord.track != ConnectionTrack::Payload {
            1
        } else if port.value_kind == optional_kind {
            SEED_BYTES
        } else {
            match port.value_kind.as_str() {
                RESOURCE_REFERENCE_INFO_ID => MAXIMUM_RESOURCE_REFERENCE_ENCODED_BYTES as u32,
                conduit_web::JSON_TEXT_INFO_ID
                | conduit_semantic_catalog::RECORDING_CHUNK_INFO_ID => 4096,
                unknown => panic!("unreviewed fixture Cord type {unknown}"),
            }
        };
        connections.insert(
            (
                cord.source_gear_id.clone(),
                cord.source_port_id.clone(),
                cord.sink_gear_id.clone(),
                cord.sink_port_id.clone(),
            ),
            conduit_planner::ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: maximum,
            },
        );
    }
    let mut boundary = BTreeMap::new();
    for (direction, bindings) in [
        (PortDirection::Input, &compiled.plot.input_bindings),
        (PortDirection::Output, &compiled.plot.output_bindings),
    ] {
        for port in bindings {
            let maximum = match port.front_port_id.as_str() {
                "json" => 4096,
                "reference" => MAXIMUM_RESOURCE_REFERENCE_ENCODED_BYTES as u32,
                "current" => SEED_BYTES,
                other => panic!("unreviewed boundary {other}"),
            };
            boundary.insert(
                conduit_planner::ForeBoundaryKey {
                    direction,
                    front_port_id: port.front_port_id.clone(),
                    track: port.track,
                },
                conduit_planner::ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: maximum,
                },
            );
        }
    }
    let grants = selection
        .map(|s| vec![s.authority().clone()])
        .unwrap_or_default();
    let empty = BTreeMap::new();
    let plan = conduit_planner::plan_expanded_authoring_with_connection_limits(
        &compiled.plot,
        hosts,
        &placements,
        &["conduit.base/local@1".into()],
        conduit_planner::PlanningOptions {
            connection_bases: &empty,
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 4096,
            authority_grants: &grants,
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &connections,
        &boundary,
    )
    .unwrap();
    assert!(verify_plan(&plan));
    assert_eq!(plan.fragments.len(), 1);
    assert_eq!(plan.fragments[0].host_id, host.host_id);
    assert_eq!(plan.fragments[0].boot_id, host.boot_id);
    let seed = &plan.fragments[0].states[0];
    assert_eq!(plan.fragments[0].states.len(), 1);
    assert_eq!(seed.lifetime, StateLifetime::Body);
    assert_eq!(seed.maximum_value_bytes, SEED_BYTES);
    plan
}
pub fn session(
    plan: Plan,
    previous: Option<Body>,
    sequence: u64,
    tag: &str,
) -> BodyPlanningSession {
    let body = staged_body(&plan, previous, sequence, tag);
    let resident = ResidentPlot::new(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
    );
    BodyPlanningSession::prepare(
        &body,
        sequence,
        format!("sign/{tag}/{sequence}/wake").into(),
        vec![BodyPlotPlan {
            plot: resident,
            plan,
        }],
    )
    .unwrap()
}
/// Actual workload transitions before any Wake or execution is proposed.
pub fn staged_body(plan: &Plan, previous: Option<Body>, sequence: u64, tag: &str) -> Body {
    let resident = ResidentPlot::new(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
    );
    let mut body = previous.unwrap_or_else(|| {
        Body::born(
            resident.source_document_id.clone(),
            resident.checked_plot_id.clone(),
            1,
            format!("sign/{tag}/born").into(),
        )
        .unwrap()
    });
    let prior = body.workset.plots().to_vec();
    if !prior.contains(&resident) {
        body = body
            .admit_plot(
                resident.clone(),
                format!("sign/{tag}/{sequence}/admit").into(),
            )
            .unwrap();
    }
    for old in prior.into_iter().filter(|old| old != &resident) {
        body = body
            .remove_plot(&old, format!("sign/{tag}/{sequence}/remove").into())
            .unwrap();
    }
    body
}
pub fn seed_identity(plan: &Plan) -> (&StateId, &KindId, u32) {
    let seed = &plan.fragments[0].states[0];
    (&seed.state_id, &seed.value_kind, seed.maximum_value_bytes)
}

/// Retain the actual terminal Wake; reopening an Awake Body is invalid.
pub fn retained(
    session: &BodyPlanningSession,
    report: &conduit_std_host::body_execution::BodyRunReport,
) -> Body {
    let wake = if matches!(report.terminal, TerminalDisposition::Failed { .. }) {
        report
            .wake_at_start
            .fail(report.terminal_sign.sign_id.clone())
    } else {
        report
            .wake_at_start
            .lull(report.terminal_sign.sign_id.clone())
    }
    .unwrap();
    session
        .body()
        .retain_after_lull(
            &wake,
            format!("sign/{}/retained", report.play.active_play_id.as_str()).into(),
        )
        .unwrap()
}

/// Root abandons an unplayed proposal without inventing a Started/report.
pub fn abandon(session: &BodyPlanningSession, tag: &str) -> Body {
    let wake = session
        .wake()
        .lull(format!("sign/{tag}/abandoned").into())
        .unwrap();
    session
        .body()
        .retain_after_lull(&wake, format!("sign/{tag}/retained").into())
        .unwrap()
}
