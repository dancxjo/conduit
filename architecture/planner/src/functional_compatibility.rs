use crate::prelude::*;
use crate::{PlacementChoice, PlacementChoices, PlannerError};
use alloc::collections::BTreeMap;
use conduit_core::HostAdvertisement;
use conduit_plot::{CheckedConnection, CheckedGear};
mod quantity_selection;

pub(crate) fn default_placements_unvalidated(
    gears: &[CheckedGear],
    connections: &[CheckedConnection],
    hosts: &[HostAdvertisement],
) -> Result<PlacementChoices, PlannerError> {
    let demands = crate::resolve_numerical_consumers(gears, connections)?;
    if quantity_selection::needed(gears, hosts) {
        return quantity_selection::select(gears, connections, hosts);
    }
    if hosts.is_empty() {
        return Err(PlannerError::UnknownHost("hosts is empty".to_string()));
    }
    let mut by_gear = BTreeMap::new();
    let mut selected_counts = BTreeMap::new();
    for gear in gears {
        let candidates = hosts
            .iter()
            .enumerate()
            .flat_map(|(host_index, host)| {
                host.capabilities
                    .iter()
                    .map(move |offer| (host_index, host, offer))
            })
            .filter(|(_, _, offer)| gear.accepts_realization(offer))
            .collect::<Vec<_>>();
        let mut candidates =
            crate::language_coverage::filter_candidates(gear, candidates, |candidate| {
                (candidate.1, candidate.2)
            })?;
        candidates = crate::numerical_realization::routed::filter_routed(
            gear,
            candidates,
            |c| (c.1, c.2),
            &demands,
        )?;
        candidates.retain(|(_, host, offer)| {
            selected_counts
                .get(&(host.host_id.clone(), offer.capability_id.clone()))
                .copied()
                .unwrap_or(0)
                < offer.limits.max_active_instances
        });
        candidates.sort_by_key(|(host_index, _, offer)| {
            (
                crate::functional_compatibility::retention_rank(gear, offer),
                *host_index,
                offer.kind_id != gear.kind_id,
                offer.capability_id.clone(),
            )
        });
        let (_, host, offer) = candidates
            .first()
            .copied()
            .ok_or_else(|| PlannerError::UnknownCapability(gear.kind_id.as_str().to_string()))?;
        *selected_counts
            .entry((host.host_id.clone(), offer.capability_id.clone()))
            .or_default() += 1;
        by_gear.insert(
            gear.gear_id.clone(),
            PlacementChoice {
                host_id: host.host_id.clone(),
                capability_id: offer.capability_id.clone(),
            },
        );
    }
    Ok(PlacementChoices { by_gear })
}

// Prefer the exact horizon when several Backs implement the same State.
// Keep an unsupported last choice for the precise retention diagnostic.
fn retention_rank(gear: &CheckedGear, offer: &conduit_core::CapabilityOffer) -> (bool, bool) {
    let Some(entry) = gear
        .configuration
        .iter()
        .find(|entry| entry.key == "retained-duration")
    else {
        return (false, false);
    };
    let conduit_core::ConfigurationValue::Text(duration) = &entry.value else {
        return (true, true);
    };
    let Ok(required) = crate::state_lifetime(duration, &gear.gear_id) else {
        return (true, true);
    };
    offer.state_retention.map_or((true, true), |support| {
        (
            !support.supports(required),
            support.maximum_lifetime != required,
        )
    })
}
