//! Independently replay the actual installed closed NumericalResult Cords.
//! NumericalResult is not the qualified Near CPEv5 schema; each receipt is
//! derived from its exact selected property and unchanged checked source.
use super::{Inventory, Target};
use conduit_core::{
    ConnectionTrack, ExactNumericWork, PlanFragment, PlannedGear, PreparedNumericalRealization,
    NUMERICAL_DEMAND_MAX_WORK,
};
use conduit_plot::{CheckedGear, ExpandedAuthoringPlot};
use std::{collections::BTreeMap, fmt::Write};

fn matches(
    source: &conduit_plot::ExpandedCanonicalPlot,
    fragment: &PlanFragment,
    checked: &CheckedGear,
    planned: &PlannedGear,
) -> bool {
    let Some(provenance) = source
        .provenance
        .iter()
        .find(|entry| entry.gear_id == checked.gear_id.as_str())
    else {
        return false;
    };
    let span = provenance.source_span;
    // Independently compare the actual checked source extent. These are checked
    // source coordinates, not inferred from a historical artifact's assertion.
    let same_span = planned.source_span.is_some_and(|p| {
        Some(p.start) == u64::try_from(span.start).ok()
            && Some(p.end) == u64::try_from(span.end).ok()
            && Some(p.line) == u64::try_from(span.line).ok()
            && Some(p.column) == u64::try_from(span.column).ok()
            && Some(p.end_line) == u64::try_from(span.end_line).ok()
            && Some(p.end_column) == u64::try_from(span.end_column).ok()
    });
    checked.gear_id == planned.gear_id
        && checked.kind_id == planned.kind_id
        && checked.kind_contract_revision == planned.kind_contract_revision
        && checked.configuration == planned.configuration
        && checked.semantic_contract == planned.semantic_contract
        && checked.inputs == planned.inputs
        && checked.outputs == planned.outputs
        && checked.terminal_transductions == planned.terminal_transductions
        && checked.pool_references == planned.pool_references
        && same_span
        && planned.host_id == fragment.host_id
        && planned.boot_id == fragment.boot_id
        && planned.offer_generation == fragment.offer_generation
        && planned.placement_id
            == conduit_planner::checked_placement_identity(
                &fragment.checked_plot_id,
                &planned.gear_id,
                &planned.host_id,
                &planned.capability_id,
            )
        && !planned.capability_id.as_str().is_empty()
        && !planned.implementation_id.as_str().is_empty()
        && !planned.artifact_id.as_str().is_empty()
        && !planned.execution_profile_id.as_str().is_empty()
        && planned.authority.is_empty()
}
// Recipients are not duplicated. The actual reviewed numerical Face owns a
// bounded presentation HostCall and one ordinary Face resource, neither of
// which is authority or proof of current resource availability.
fn recorded_consumer_matches(gear: &PlannedGear) -> bool {
    if gear.kind_id.as_str() != conduit_semantic_catalog::NUMERICAL_FACE_KIND {
        return false;
    }
    let offer = conduit_std_offers::numerical_face_std_offer();
    gear.capability_id == offer.capability_id
        && gear.execution_profile_id == offer.implementation.execution_profile_id
        && gear.implementation_id == offer.implementation.implementation_id
        && gear.artifact_id == offer.implementation.artifact_id
        && gear.limits == offer.limits
        && gear.host_calls == offer.host_calls
        && offer.authority_requirements.is_empty()
        && gear.resources.len() == offer.resource_requirements.len()
        && offer.resource_requirements.iter().all(|need| {
            gear.resources
                .iter()
                .filter(|binding| {
                    binding.class_id == need.class_id
                        && binding.units == need.units
                        && !binding.pool_id.as_str().is_empty()
                        && binding.protected.is_none()
                        && binding.compute.is_none()
                        && binding.content.is_none()
                })
                .count()
                == 1
        })
}
pub(super) fn render(
    inventory: &Inventory<'_>,
    fragment: &PlanFragment,
    authoring: &ExpandedAuthoringPlot,
    text: &mut String,
) -> Result<(), String> {
    let source = &authoring.expanded;
    let Some(scope) = conduit_planner::ClosedNumericalAlternatives::for_inspection(source)
        .map_err(|why| why.to_string())?
    else {
        if source
            .gears
            .iter()
            .any(|gear| gear.kind_id.as_str() == conduit_semantic_catalog::NUMERICAL_REALIZE_KIND)
        {
            text.push_str("Numerical routes listed structurally only. This graph is outside direct receipt verification.\n");
        }
        return Ok(());
    };
    if source.source_document_id != fragment.source_document_id
        || source.checked_plot_id != fragment.checked_plot_id
        || source.expanded_plot_id != fragment.expanded_plot_id
    {
        return Err("numerical alternative replay Source identities differ".into());
    }
    if inventory.play.play.lifecycle != conduit_observatory::PlanLifecycle::Completed
        || inventory.play.play.terminal_disposition
            != Some(conduit_core::TerminalDisposition::Completed)
        || inventory.gap.is_some()
    {
        return Err(
            "numerical alternative replay unverified: requires complete Play and routed retention"
                .into(),
        );
    }
    let original = source
        .gears
        .iter()
        .find(|g| &g.gear_id == scope.producer())
        .ok_or("checked numerical producer missing")?;
    let expected_consumers = scope.demands().count();
    let producers = fragment
        .placements
        .iter()
        .filter(|p| p.gear_id == original.gear_id)
        .take(3)
        .collect::<Vec<_>>();
    if producers.is_empty()
        || producers.len() > 2
        || fragment.placements.len() != expected_consumers + producers.len()
        || fragment.connections.len() != expected_consumers
        || !fragment.fore_ports.is_empty()
    {
        return Err(
            "numerical alternative replay incomplete or foreign checked placement/Cord coverage"
                .into(),
        );
    }
    // Structural physical selection must be checked independently of the
    // artifact hash and the numerical payload. This is historical integrity,
    // not authentication of an installed capability or live Host authority.
    let split =
        conduit_planner::validate_split_fragment(fragment).map_err(|why| why.to_string())?;
    if (producers.len() == 2) != split {
        return Err("numerical alternative replay inconsistent split structure".into());
    }
    let mut certificates = BTreeMap::new();
    let (request, _) = conduit_semantic_catalog::numerical_realize_configuration(
        original.kind_contract_revision.as_str(),
        &original.configuration,
        &mut ExactNumericWork::new(NUMERICAL_DEMAND_MAX_WORK),
    )?;
    for selected in producers {
        if !matches(source, fragment, original, selected)
            || !selected.host_calls.is_empty()
            || !selected.resources.is_empty()
            || selected.base.is_some()
            || !conduit_core::valid_realization_properties(&selected.realization_properties)
            || selected.realization_properties.len() != 1
        {
            return Err(
                "numerical alternative replay changed authored producer or certificate".into(),
            );
        }
        let cert = PreparedNumericalRealization::from_property(
            &selected.realization_properties[0],
            &mut ExactNumericWork::new(NUMERICAL_DEMAND_MAX_WORK),
        )
        .map_err(|why| format!("numerical selected certificate: {why:?}"))?;
        // A single direct receipt needs the same exact recorded Back check
        // as a physical split. Preserve historical semantic replay for older
        // shared multi-consumer records predating that recorded-offer law.
        if split || expected_consumers == 1 {
            conduit_std_host::validate_recorded_closed_numerical_offer(selected, &cert)?;
        }
        if cert.source() != request.source() {
            return Err("numerical alternative replay changed authored denotation".into());
        }
        let bytes = conduit_semantic_catalog::numerical_result_value(&cert)?
            .canonical_bytes()
            .map_err(|why| format!("numerical result encode: {why:?}"))?;
        if certificates
            .insert(selected.placement_id.clone(), (Box::new(cert), bytes))
            .is_some()
        {
            return Err("duplicate numerical alternative placement".into());
        }
    }
    let mut used = std::collections::BTreeSet::new();
    let mut matched_routes = std::collections::BTreeSet::new();
    for (endpoints, demand) in scope.demands() {
        let original_consumer = source
            .gears
            .iter()
            .find(|g| g.gear_id == endpoints.2)
            .ok_or("checked consumer missing")?;
        let mut consumers = fragment.placements.iter().filter(|p| {
            matches(source, fragment, original_consumer, p) && recorded_consumer_matches(p)
        });
        let consumer = consumers
            .next()
            .filter(|_| consumers.next().is_none())
            .ok_or("numerical alternative replay absent or duplicate exact checked consumer")?;
        let mut cords = fragment.connections.iter().filter(|c| {
            c.sink_placement_id == consumer.placement_id
                && c.sink_port_id == endpoints.3
                && c.source_port_id == endpoints.1
                && c.track == ConnectionTrack::Payload
        });
        let cord = cords
            .next()
            .filter(|_| cords.next().is_none())
            .ok_or("numerical alternative replay missing or duplicate checked Cord")?;
        let checked = source
            .connections
            .iter()
            .find(|c| {
                c.source_gear_id == endpoints.0
                    && c.source_port_id == endpoints.1
                    && c.sink_gear_id == endpoints.2
                    && c.sink_port_id == endpoints.3
            })
            .ok_or("checked numerical Cord missing")?;
        if cord.connection_id
            != conduit_planner::checked_connection_identity(&source.checked_plot_id, checked)
            || cord.value_kind != checked.value_kind
            || cord.temporal != checked.temporal
            || cord.track != checked.track
            || cord.selected_line.is_some()
            || !cord.admitted_lines.is_empty()
        {
            return Err("numerical alternative replay changed checked Cord meaning".into());
        }
        let (cert, expected) = certificates
            .get(&cord.source_placement_id)
            .ok_or("numeric Cord routed from foreign physical producer")?;
        demand
            .policy()
            .admits(
                &request,
                cert,
                &mut ExactNumericWork::new(NUMERICAL_DEMAND_MAX_WORK),
            )
            .map_err(|why| {
                format!("numerical Cord demand refuses selected certificate: {why:?}")
            })?;
        let mut routes = inventory
            .routes
            .iter()
            .filter(|r| matches!(&r.target,Target::Cord(id) if *id==cord.connection_id));
        let route = routes.next().filter(|_| routes.next().is_none()).ok_or(
            "numerical alternative replay requires exactly one retained Value per checked Cord",
        )?;
        if route.producer != cord.source_placement_id
            || route.port != cord.source_port_id
            || route.track != cord.track
            || route.kind != cord.value_kind
            || route.bytes.as_ref() != expected.as_slice()
        {
            return Err(
                "numerical alternative retained Value differs from selected certified receipt"
                    .into(),
            );
        }
        used.insert(cord.source_placement_id.clone());
        matched_routes.insert(cord.connection_id.clone());
        writeln!(text,"numerical alternative verified original gear {} physical placement {} Cord {} consumer {} selected {:?} independently certified receipt bytes {}",original.gear_id.as_str(),cord.source_placement_id.as_str(),cord.connection_id.as_str(),consumer.gear_id.as_str(),cert.algorithm(),expected.len()).unwrap();
    }
    if used.len() != certificates.len()
        || matched_routes.len() != expected_consumers
        || inventory.routes.len() != expected_consumers
    {
        return Err(
            "numerical alternative replay orphan placement or extraneous retained Value".into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests;
