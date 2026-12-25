//! Shared exact placement selection for checked and expanded Plots.
use super::{select_realization_with_characteristics_routed, validate_advertisements};
use crate::observations::validate_resource_observations;
use crate::realization::{consume_selected_capacity, reject_unknown_operation_inputs};
use crate::requirements::HardRealizationRequirements;
use crate::{PlacementChoices, PlannerError, RealizationPolicy};
use alloc::collections::BTreeMap;
use conduit_core::{GearId, HostAdvertisement, RealizationAdvertisement, ResourceObservation};
use conduit_plot::{CheckedConnection, CheckedGear};

pub(crate) fn select_characteristic_placements(
    gears: &[CheckedGear],
    connections: &[CheckedConnection],
    hosts: &[HostAdvertisement],
    requirements: &BTreeMap<GearId, HardRealizationRequirements>,
    advertisements: &[RealizationAdvertisement],
    observations: &[ResourceObservation],
    policies: &BTreeMap<GearId, RealizationPolicy>,
) -> Result<PlacementChoices, PlannerError> {
    let demands = crate::resolve_numerical_consumers(gears, connections)?;
    reject_unknown_operation_inputs(gears, requirements, policies)?;
    validate_resource_observations(hosts, observations)?;
    validate_advertisements(hosts, advertisements)?;
    let mut remaining = observations.to_vec();
    let mut by_gear = BTreeMap::new();
    for gear in gears {
        let choice = select_realization_with_characteristics_routed(
            gear,
            hosts,
            advertisements,
            requirements
                .get(&gear.gear_id)
                .unwrap_or(&HardRealizationRequirements::default()),
            &remaining,
            policies
                .get(&gear.gear_id)
                .unwrap_or(&RealizationPolicy::default()),
            demands.get(&gear.gear_id),
        )
        .map_err(|refusal| refusal.reason)?
        .choice;
        consume_selected_capacity(hosts, &choice, &mut remaining)?;
        by_gear.insert(gear.gear_id.clone(), choice);
    }
    let mut plain_requirements = requirements.clone();
    for requirement in plain_requirements.values_mut() {
        requirement.predicates.clear();
        requirement.minimum_characteristic_counts.clear();
        requirement.maximum_characteristic_counts.clear();
        requirement.required_characteristic_flags.clear();
        requirement.required_characteristic_labels.clear();
    }
    let placements = PlacementChoices { by_gear };
    crate::requirements::validate_hard_requirements(
        gears,
        hosts,
        &placements,
        &plain_requirements,
    )?;

    Ok(placements)
}
