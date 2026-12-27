//! Whole-Plan deadline admission. A trusted timing producer supplies one
//! inclusive WCET for every supported sealed Plan, covering all allowed
//! inputs, scheduling, transfers and effects. This is never inferred from
//! forecast samples. The caller owns the validity of the cited basis.
use super::*;
use crate::{
    admit_deadline_region, DeadlineAdmission, DeadlineRegion, PerformanceIntent, TimingDependency,
    TimingFacts, WcetRefusal,
};
use alloc::{boxed::Box, string::ToString};
use conduit_core::PlanId;

pub(super) const MAXIMUM_BASES: usize = 64;

#[derive(Debug)]
pub struct GlobalDeadline<'a> {
    pub deadline_us: u32,
    pub maximum_resource_units: u32,
    /// Each realization_id must be the complete sealed PlanId.
    pub whole_plan_facts: &'a [TimingFacts],
}

#[derive(Debug, Default)]
pub struct DeadlineChecks {
    pub missing_plans: u32,
    pub refused_plans: u32,
    pub first_refusal: Option<Box<(PlanId, WcetRefusal)>>,
}

#[derive(Debug)]
pub enum GlobalDeadlineRefusal {
    InvalidContract,
    DuplicatePlan,
    Placement {
        reason: GlobalPlacementRefusal,
        checks: DeadlineChecks,
    },
}

#[derive(Debug)]
pub struct DeadlinePlacement {
    pub placement: GlobalPlacementResult,
    pub admission: DeadlineAdmission,
    pub checks: DeadlineChecks,
}

pub(in crate::resource_cost) trait DeadlineGate {
    fn accepts(&mut self, plan: &Plan) -> bool;
}

struct WholePlanGate {
    entries: BTreeMap<PlanId, Result<DeadlineAdmission, WcetRefusal>>,
    checks: DeadlineChecks,
}

impl DeadlineGate for WholePlanGate {
    fn accepts(&mut self, plan: &Plan) -> bool {
        match self.entries.get(&plan.plan_id) {
            None => {
                self.checks.missing_plans += 1;
                false
            }
            Some(Err(reason)) => {
                self.checks.refused_plans += 1;
                self.checks
                    .first_refusal
                    .get_or_insert_with(|| Box::new((plan.plan_id.clone(), reason.clone())));
                false
            }
            Some(Ok(_)) => true,
        }
    }
}

/// Search only assignments with an exact whole-Plan WCET basis. Cost
/// forecasts rank feasible assignments and cannot discharge this obligation.
/// Ordinary hard checks and observed capacity remain mandatory.
pub fn plan_global_bounded_response(
    plot: &CheckedPlot,
    inputs: CostPlanningInputs<'_, '_>,
    budget: GlobalPlacementBudget,
    deadline: GlobalDeadline<'_>,
    work: &mut ExactNumericWork,
) -> Result<DeadlinePlacement, GlobalDeadlineRefusal> {
    use GlobalDeadlineRefusal as R;
    if deadline.deadline_us == 0
        || deadline.whole_plan_facts.len() > MAXIMUM_BASES
        || inputs.operations.len() > MAXIMUM_COST_PLANNING_OPERATIONS
        || inputs
            .operations
            .iter()
            .any(|op| op.intent != PerformanceIntent::BoundedResponse)
    {
        return Err(R::InvalidContract);
    }
    let mut gate = WholePlanGate {
        entries: BTreeMap::new(),
        checks: DeadlineChecks::default(),
    };
    for facts in deadline.whole_plan_facts {
        let id = facts.realization_id.as_str();
        if id.is_empty()
            || id.len() > MAXIMUM_COST_ID_BYTES
            || facts.basis_id.as_ref().is_some_and(|basis| {
                basis.len() > MAXIMUM_COST_ID_BYTES
                    || (!basis.is_empty() && basis.trim().is_empty())
            })
        {
            return Err(R::InvalidContract);
        }
        let result = admit_deadline_region(&DeadlineRegion {
            region_id: id.to_string(),
            deadline_us: deadline.deadline_us,
            maximum_resource_units: deadline.maximum_resource_units,
            dependencies: alloc::vec![TimingDependency {
                dependency_id: id.to_string(),
                facts: facts.clone()
            }],
        });
        if gate.entries.insert(PlanId::from(id), result).is_some() {
            return Err(R::DuplicatePlan);
        }
    }
    let placement = match plan_global(
        plot,
        inputs,
        budget,
        GlobalPlacementObjective::AggregateFulfillmentTime,
        None,
        Some(&mut gate),
        work,
    ) {
        Ok(placement) => placement,
        Err(reason) => {
            return Err(R::Placement {
                reason,
                checks: gate.checks,
            })
        }
    };
    let admission = gate
        .entries
        .remove(&placement.plan.plan_id)
        .and_then(Result::ok)
        .ok_or(R::InvalidContract)?;
    Ok(DeadlinePlacement {
        placement,
        admission,
        checks: gate.checks,
    })
}
