//! Check the authored front and size its ordinary local Fore queues exactly.
use super::*;
use conduit_planner::*;
use conduit_plot::*;
use std::collections::BTreeMap;

pub(super) fn selected(
    host: &StdHost,
    grant: &AuthorityGrant,
    input: u32,
    output: u32,
) -> Result<Plan, OpenError> {
    if host.native_source_planning_grant() != Some(grant) {
        return Err(OpenError::Withdrawn);
    }
    let (source, entry, output_port) = match grant.subject_kind.as_str() {
        OPEN_KIND => (
            include_str!("../../../../../proof/fixtures/plots/document-open.conduit"),
            "document-open",
            "opened",
        ),
        CREATE_KIND => (
            include_str!("../../../../../proof/fixtures/plots/document-create.conduit"),
            "document-create",
            "created",
        ),
        _ => return Err(OpenError::Plan),
    };
    let mut startup = StartupCatalog::new();
    startup
        .insert_value_kind_alias("Text", kind_id("value/text"))
        .map_err(|_| OpenError::Plan)?;
    let mut profiles = ProfileCatalog::new();
    declare(&mut startup, &mut profiles)?;
    let doc = check_syntax_document(&parse_syntax_document(source), &startup)
        .map_err(|_| OpenError::Plan)?;
    let plot =
        expand_canonical_plot_for_authoring(&doc, entry, &profiles).map_err(|_| OpenError::Plan)?;
    let hosts = [host.advertisement().clone()];
    let placements =
        default_expanded_placements(&plot.expanded, &hosts).map_err(|_| OpenError::Plan)?;
    let limits = [
        (PortDirection::Input, "request", input),
        (PortDirection::Output, output_port, output),
    ]
    .into_iter()
    .map(|(direction, id, byte_capacity)| {
        (
            ForeBoundaryKey {
                direction,
                front_port_id: id.into(),
                track: ConnectionTrack::Payload,
            },
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity,
            },
        )
    })
    .collect();
    plan_expanded_authoring_with_options(
        &plot,
        &hosts,
        &placements,
        &["conduit.base/local@1".into()],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: input.max(output),
            authority_grants: std::slice::from_ref(grant),
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &limits,
    )
    .map_err(|_| OpenError::Plan)
}
