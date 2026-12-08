//! Select placements and seal their characteristics through ordinary planning.
use super::{select_realization_with_characteristics, validate_advertisements};
use crate::observations::validate_resource_observations;
use crate::realization::{consume_selected_capacity, reject_unknown_operation_inputs};
use crate::requirements::HardRealizationRequirements;
use crate::{PlacementChoices, PlannerError, RealizationPolicy};
use alloc::collections::BTreeMap;
use alloc::string::ToString;
use conduit_core::{
    BaseImplementationId, GearId, HostAdvertisement, Plan, RealizationAdvertisement,
    ResourceObservation,
};
use conduit_plot::CheckedPlot;

pub fn plan_selected_realizations_with_characteristics(
    plot: &CheckedPlot,
    hosts: &[HostAdvertisement],
    bases: &[BaseImplementationId],
    requirements: &BTreeMap<GearId, HardRealizationRequirements>,
    advertisements: &[RealizationAdvertisement],
    observations: &[ResourceObservation],
    policies: &BTreeMap<GearId, RealizationPolicy>,
) -> Result<Plan, PlannerError> {
    plan_selected_realizations_with_characteristics_and_authority(
        plot,
        SelectedRealizationPlanning {
            hosts,
            bases,
            requirements,
            advertisements,
            observations,
            policies,
            connection_item_capacity: conduit_core::DEFAULT_CONNECTION_ITEM_CAPACITY,
            connection_byte_capacity: conduit_core::DEFAULT_CONNECTION_BYTE_CAPACITY,
            authority_grants: &[],
        },
    )
}

pub struct SelectedRealizationPlanning<'a> {
    pub hosts: &'a [HostAdvertisement],
    pub bases: &'a [BaseImplementationId],
    pub requirements: &'a BTreeMap<GearId, HardRealizationRequirements>,
    pub advertisements: &'a [RealizationAdvertisement],
    pub observations: &'a [ResourceObservation],
    pub policies: &'a BTreeMap<GearId, RealizationPolicy>,
    pub connection_item_capacity: u16,
    pub connection_byte_capacity: u32,
    pub authority_grants: &'a [conduit_core::AuthorityGrant],
}

/// Selects against fresh resource observations and exact realization facts,
/// then seals independently supplied authority grants into the ordinary plan.
pub fn plan_selected_realizations_with_characteristics_and_authority(
    plot: &CheckedPlot,
    options: SelectedRealizationPlanning<'_>,
) -> Result<Plan, PlannerError> {
    let SelectedRealizationPlanning {
        hosts,
        bases,
        requirements,
        advertisements,
        observations,
        policies,
        connection_item_capacity,
        connection_byte_capacity,
        authority_grants,
    } = options;
    let connection_bases = BTreeMap::new();
    let line_candidates = BTreeMap::new();
    plan_selected_realizations_with_characteristics_and_options(
        plot,
        hosts,
        bases,
        requirements,
        advertisements,
        observations,
        policies,
        crate::PlanningOptions {
            connection_bases: &connection_bases,
            line_candidates: &line_candidates,
            connection_item_capacity,
            connection_byte_capacity,
            authority_grants,
            protected_resource_grants: &[],
            line_offers: &[],
        },
    )
}

/// Selects through the generic policy language and seals the result through
/// the ordinary Line, resource, and authority Plan machinery.
#[allow(clippy::too_many_arguments)]
pub fn plan_selected_realizations_with_characteristics_and_options(
    plot: &CheckedPlot,
    hosts: &[HostAdvertisement],
    bases: &[BaseImplementationId],
    requirements: &BTreeMap<GearId, HardRealizationRequirements>,
    advertisements: &[RealizationAdvertisement],
    observations: &[ResourceObservation],
    policies: &BTreeMap<GearId, RealizationPolicy>,
    planning_options: crate::PlanningOptions<'_>,
) -> Result<Plan, PlannerError> {
    plan_selected_realizations_with_connection_limits(
        plot,
        hosts,
        bases,
        requirements,
        advertisements,
        observations,
        policies,
        planning_options,
        &BTreeMap::new(),
    )
}

/// Select realizations with the supplied per-Cord queue limits and seal their authority.
#[allow(clippy::too_many_arguments)]
pub fn plan_selected_realizations_with_connection_limits(
    plot: &CheckedPlot,
    hosts: &[HostAdvertisement],
    bases: &[BaseImplementationId],
    requirements: &BTreeMap<GearId, HardRealizationRequirements>,
    advertisements: &[RealizationAdvertisement],
    observations: &[ResourceObservation],
    policies: &BTreeMap<GearId, RealizationPolicy>,
    planning_options: crate::PlanningOptions<'_>,
    connection_limits: &BTreeMap<crate::ConnectionEndpoints, crate::ConnectionQueueLimits>,
) -> Result<Plan, PlannerError> {
    reject_unknown_operation_inputs(plot, requirements, policies)?;
    validate_resource_observations(hosts, observations)?;
    validate_advertisements(hosts, advertisements)?;
    let mut remaining = observations.to_vec();
    let mut by_gear = BTreeMap::new();
    for gear in &plot.gears {
        let choice = select_realization_with_characteristics(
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
        )?;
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
    crate::requirements::validate_hard_requirements(plot, hosts, &placements, &plain_requirements)?;
    plot.validate_identities()
        .map_err(|error| PlannerError::InvalidPlotIdentity(error.to_string()))?;
    let plan = crate::validated_planning::plan_validated_plot_with_connection_limits(
        plot,
        hosts,
        &placements,
        bases,
        planning_options,
        connection_limits,
    )?;
    crate::characteristic_sealing::seal_characteristics(plan, advertisements)
}
