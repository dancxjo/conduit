//! Application-owned finite queue budgets around shared Body/Wake helpers.
use super::source;
use super::source::{Compiled, SEED_BYTES};
use conduit_core::*;
use std::collections::BTreeMap;
// Existing helper's `plan` recognizes neutral fixture port names. Reuse its
// lifecycle operations; derive this application's boundaries from typed ports.
#[allow(dead_code)]
#[path = "../body_residence/body.rs"]
mod shared;
pub use shared::{abandon, retained, seed_identity, session, staged_body};
pub fn plan(
    compiled: &Compiled,
    host: &HostAdvertisement,
    selection: Option<&conduit_std_host::json_snapshot_file::SelectedJsonSnapshotResidence>,
) -> Plan {
    let hosts = std::slice::from_ref(host);
    let placements =
        conduit_planner::default_expanded_placements(&compiled.plot.expanded, hosts).unwrap();
    let optional = compiled.value_type.profile().unwrap().value_kind().clone();
    let maximum = |kind: &KindId| {
        if kind == &optional {
            SEED_BYTES
        } else {
            match kind.as_str() {
                RESOURCE_REFERENCE_INFO_ID => MAXIMUM_RESOURCE_REFERENCE_ENCODED_BYTES as u32,
                conduit_web::JSON_TEXT_INFO_ID => 4096,
                other => panic!("unreviewed application port type {other}"),
            }
        }
    };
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
        assert_eq!(cord.track, ConnectionTrack::Payload);
        connections.insert(
            (
                cord.source_gear_id.clone(),
                cord.source_port_id.clone(),
                cord.sink_gear_id.clone(),
                cord.sink_port_id.clone(),
            ),
            conduit_planner::ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: maximum(&port.value_kind),
            },
        );
    }
    let mut boundaries = BTreeMap::new();
    for (direction, bindings) in [
        (PortDirection::Input, &compiled.plot.input_bindings),
        (PortDirection::Output, &compiled.plot.output_bindings),
    ] {
        for binding in bindings {
            let gear = compiled
                .plot
                .expanded
                .gears
                .iter()
                .find(|g| g.gear_id == binding.gear_id)
                .unwrap();
            let ports = if direction == PortDirection::Input {
                &gear.inputs
            } else {
                &gear.outputs
            };
            let port = ports
                .iter()
                .find(|p| p.port_id == binding.gear_port_id)
                .unwrap();
            assert_eq!(binding.track, ConnectionTrack::Payload);
            boundaries.insert(
                conduit_planner::ForeBoundaryKey {
                    direction,
                    front_port_id: binding.front_port_id.clone(),
                    track: binding.track,
                },
                conduit_planner::ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: maximum(&port.value_kind),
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
        &boundaries,
    )
    .unwrap();
    assert!(verify_plan(&plan));
    assert_eq!(plan.fragments.len(), 1);
    assert_eq!(plan.fragments[0].states.len(), 1);
    let state = &plan.fragments[0].states[0];
    assert_eq!(state.lifetime, StateLifetime::Body);
    assert_eq!(state.maximum_value_bytes, SEED_BYTES);
    plan
}
