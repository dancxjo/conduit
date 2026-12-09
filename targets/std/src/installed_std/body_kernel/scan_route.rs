//! Exact pre-Play child-pool handoff for supported pure domain-owned scans.

use super::super::{back::BackBudget, body_scan_back::BodyScanBack};
use conduit_body::BodyPlotPlan;
use conduit_core::{
    prepare_plan_on_hosts, ActivePlayId, PlacementId, PlannedActivationEntry,
    PreparationHostIdentity,
};
use std::borrow::Borrow;

pub(super) struct PreparedBodyScan {
    pub partition: usize,
    pub owner: PlacementId,
    pub budget: BackBudget,
    pub back: Option<conduit_composite::KernelScanBack>,
}

pub(super) fn prepare(
    partitions: &[impl Borrow<BodyPlotPlan>],
    parent_play: &ActivePlayId,
) -> Result<Vec<PreparedBodyScan>, String> {
    prepare_with_parsec_sources(partitions, parent_play, None)
}

pub(super) fn prepare_with_parsec_sources(
    partitions: &[impl Borrow<BodyPlotPlan>],
    parent_play: &ActivePlayId,
    parsec_sources: Option<&std::sync::Arc<crate::flow_activation::ParsecSourcePlans>>,
) -> Result<Vec<PreparedBodyScan>, String> {
    let mut scans = Vec::new();
    for (partition_index, partition) in partitions.iter().map(Borrow::borrow).enumerate() {
        if partition.plan.activations.is_empty() {
            continue;
        }
        if partition.plan.activations.len() != 1 {
            return Err("installed Body supports at most one exact scan per Plot".into());
        }
        let PlannedActivationEntry::Scan(planned) = &partition.plan.activations[0] else {
            if matches!(
                &partition.plan.activations[0],
                PlannedActivationEntry::Unary(_)
            ) {
                continue;
            }
            return Err("installed Body activation Kind is unsupported".into());
        };
        let fragment = partition
            .plan
            .fragments
            .first()
            .filter(|_| partition.plan.fragments.len() == 1)
            .ok_or("installed scan requires one local parent fragment")?;
        let owner = fragment
            .placements
            .iter()
            .find(|placement| placement.placement_id == planned.owner_placement_id)
            .ok_or("installed scan has no exact owner placement")?;
        let parsec =
            planned.item_input.value_kind == crate::flow_activation::parsec_command_kind()?;
        if owner.kind_id.as_str() != conduit_semantic_catalog::FLOW_SCAN_KIND
            || !owner.host_calls.is_empty()
            || !owner.resources.is_empty()
            || !owner.authority.is_empty()
            || planned.limits.maximum_items
                > if parsec {
                    32
                } else if planned.item_input.value_kind.as_str()
                    == conduit_thermostat_plot::COMMAND_KIND
                {
                    256
                } else {
                    64
                }
        {
            return Err("installed pure scan parent or bound is unsupported".into());
        }
        let thermostat =
            planned.item_input.value_kind.as_str() == conduit_thermostat_plot::COMMAND_KIND;
        if parsec {
            crate::flow_activation::validate_planned_parsec_scan(owner, planned)?;
        } else if thermostat {
            crate::flow_activation::validate_planned_thermostat_scan(owner, planned)?;
        } else {
            crate::flow_activation::validate_planned_todo_scan(owner, planned)?;
        }
        let identity = PreparationHostIdentity {
            host_id: fragment.host_id.clone(),
            boot_id: fragment.boot_id.clone(),
            offer_generation: fragment.offer_generation,
        };
        let registry = if parsec {
            crate::flow_activation::parsec_child_registry(std::sync::Arc::clone(
                parsec_sources.ok_or("Parsec scan has no current computational source custody")?,
            ))?
        } else {
            crate::flow_activation::standard_child_registry()?
        };
        let mut host = crate::flow_activation::StdActivationHost::new(identity, registry);
        let mut prepared = prepare_plan_on_hosts(&partition.plan, &mut [&mut host])
            .map_err(|error| format!("prepare exact scan Plan: {error:?}"))?;
        let install = if parsec {
            crate::flow_activation::install_pure_parsec_scan
        } else if thermostat {
            crate::flow_activation::install_pure_thermostat_scan
        } else {
            crate::flow_activation::install_pure_todo_scan
        };
        let scan = install(
            &partition.plan,
            &mut prepared,
            &planned.activation_id,
            &mut host,
        )?;
        let mut back = BodyScanBack::prepare(scan, planned)?;
        back.bind_parent_play(parent_play)?;
        let items = planned
            .limits
            .maximum_items
            .checked_add(2)
            .ok_or("installed scan value item overflow")?;
        let maximum_value_bytes = planned
            .retained_accumulator_bytes
            .max(planned.retained_item_bytes);
        let value_bytes = maximum_value_bytes
            .checked_mul(u32::from(items))
            .filter(|bytes| *bytes <= 16 * 1024 * 1024)
            .ok_or("installed scan value byte capacity exceeded")?;
        let sign_items = planned
            .limits
            .maximum_items
            .checked_mul(64)
            .and_then(|n| n.checked_add(8))
            .ok_or("installed scan Sign capacity overflow")?;
        scans.push(PreparedBodyScan {
            partition: partition_index,
            owner: planned.owner_placement_id.clone(),
            budget: BackBudget {
                value_items: items,
                value_bytes,
                host_requests: 0,
                sign_items,
                maximum_value_bytes,
            },
            back: Some(back),
        });
    }
    Ok(scans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_body::ResidentPlot;

    #[test]
    fn fixture_scan_owner_is_not_a_production_offer() {
        let plan = crate::flow_activation::tests::todo_scan_plan();
        let partition = BodyPlotPlan {
            plot: ResidentPlot::new(
                plan.source_document_id.clone(),
                plan.checked_plot_id.clone(),
            ),
            plan,
        };
        assert!(prepare(&[partition], &ActivePlayId::from("body/play/test"))
            .err()
            .expect("fixture-only scan owner must be refused")
            .contains("exact std production offer"));
    }
}
