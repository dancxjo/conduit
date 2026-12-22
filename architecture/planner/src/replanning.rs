use crate::characteristic_sealing::seal_characteristics;
use crate::characteristics::select_realization_with_characteristics;
use crate::observations::validate_resource_observations;
use crate::prelude::*;
use crate::realization::{consume_selected_capacity, reject_unknown_operation_inputs};
use crate::requirements::{validate_hard_requirements, HardRealizationRequirements};
use crate::{
    plan_with_options, PlacementChoices, PlannerError, PlanningOptions, RealizationPolicy,
};
use alloc::collections::BTreeMap;
use conduit_core::{
    BaseImplementationId, GearId, HostAdvertisement, Plan, PlanId, RealizationAdvertisement,
    ResourceObservation,
};
use conduit_plot::CheckedPlot;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RealizationReplanOutcome {
    Unchanged {
        plan_id: PlanId,
    },
    Replacement {
        previous_plan_id: PlanId,
        plan: Plan,
    },
}

/// Re-run ordinary realization planning against refreshed observations.
///
/// The previous Plan is borrowed and never rewritten. A changed realization
/// is returned only as a separately sealed replacement Plan.
#[allow(clippy::too_many_arguments)]
pub fn replan_selected_realizations_with_characteristics(
    previous: &Plan,
    plot: &CheckedPlot,
    hosts: &[HostAdvertisement],
    bases: &[BaseImplementationId],
    requirements: &BTreeMap<GearId, HardRealizationRequirements>,
    advertisements: &[RealizationAdvertisement],
    observations: &[ResourceObservation],
    policies: &BTreeMap<GearId, RealizationPolicy>,
    planning_options: PlanningOptions<'_>,
) -> Result<RealizationReplanOutcome, PlannerError> {
    if previous.source_document_id != plot.source_document_id
        || previous.checked_plot_id != plot.checked_plot_id
        || previous.expanded_plot_id != plot.expanded_plot_id
    {
        return Err(PlannerError::InvalidPlotIdentity(
            "previous Plan and replanning plot identities differ".to_string(),
        ));
    }
    reject_unknown_operation_inputs(&plot.gears, requirements, policies)?;
    validate_resource_observations(hosts, observations)?;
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
    let placements = PlacementChoices { by_gear };
    let mut plain_requirements = requirements.clone();
    for requirement in plain_requirements.values_mut() {
        requirement.minimum_characteristic_counts.clear();
        requirement.maximum_characteristic_counts.clear();
        requirement.required_characteristic_flags.clear();
        requirement.required_characteristic_labels.clear();
    }
    validate_hard_requirements(&plot.gears, hosts, &placements, &plain_requirements)?;
    let replacement = seal_characteristics(
        plan_with_options(plot, hosts, &placements, bases, planning_options)?,
        advertisements,
    )?;
    if replacement.plan_id == previous.plan_id {
        Ok(RealizationReplanOutcome::Unchanged {
            plan_id: previous.plan_id.clone(),
        })
    } else {
        Ok(RealizationReplanOutcome::Replacement {
            previous_plan_id: previous.plan_id.clone(),
            plan: replacement,
        })
    }
}
