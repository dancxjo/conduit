//! Whole-Plan observations for a pair of direct consumers. A single forecast
//! for a sink cannot price different concrete result payloads.
use super::*;
use conduit_core::{ActivePlayIdentity, CapabilityId, PlanId};

/// One matched local batch. Include preparation once, then the full first
/// execution and the sum of subsequent executions (routing and evidence
/// included). No conversion from an estimate or a different Plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NumericalBatchCost {
    pub plan: PlanId,
    pub preparation_ns: u64,
    /// A cold receipt miss followed by 1..=63 warm Plays in sequence.
    pub plays: Vec<(ActivePlayIdentity, u64)>,
}

impl NumericalBatchCost {
    pub fn total_ns(&self) -> u128 {
        u128::from(self.preparation_ns)
            + self
                .plays
                .iter()
                .map(|(_, ns)| u128::from(*ns))
                .sum::<u128>()
    }
}

pub struct NumericalComparison {
    plans: Vec<Plan>,
    exclusions: BTreeMap<ConnectionEndpoints, Vec<(CapabilityId, NumericalRealizationRefusal)>>,
    failed: Vec<([CapabilityId; 2], PlannerError)>,
}

impl NumericalComparison {
    pub fn plans(&self) -> &[Plan] {
        &self.plans
    }
    pub fn exclusions(
        &self,
    ) -> &BTreeMap<ConnectionEndpoints, Vec<(CapabilityId, NumericalRealizationRefusal)>> {
        &self.exclusions
    }
    pub fn failed_plans(&self) -> &[([CapabilityId; 2], PlannerError)] {
        &self.failed
    }

    /// Observations are supplied by the trusted measuring Host. They can
    /// order sealed candidates only. Missing, duplicated, foreign or
    /// differently amortized samples make the comparison unavailable.
    pub fn select<'a>(&'a self, costs: &[NumericalBatchCost]) -> Option<&'a Plan> {
        let plays = costs.first()?.plays.len();
        if costs.len() != self.plans.len() || !(2..=64).contains(&plays) {
            return None;
        }
        let mut best = None;
        for plan in &self.plans {
            let cost = costs.iter().find(|c| c.plan == plan.plan_id)?;
            let [fragment] = plan.fragments.as_slice() else {
                return None;
            };
            if cost.plays.len() != plays
                || cost.preparation_ns == 0
                || cost.plays.iter().any(|(play, ns)| {
                    *ns == 0
                        || !play.has_canonical_id()
                        || play.plan_id != plan.plan_id
                        || play.host_id != fragment.host_id
                        || play.boot_id != fragment.boot_id
                })
                || cost.plays.windows(2).any(|pair| {
                    pair[0].0.play_sequence.checked_add(1) != Some(pair[1].0.play_sequence)
                })
            {
                return None;
            }
            let key = (cost.total_ns(), &plan.plan_id);
            if best.as_ref().is_none_or(|(previous, _)| key < *previous) {
                best = Some((key, plan));
            }
        }
        best.map(|(_, plan)| plan)
    }
}

impl ClosedNumericalAlternatives {
    /// Enumerate shared and split placements with the same installed sinks.
    /// One local Host, two Cords and at most 32 complete assignments.
    /// No Play is started by planning. Never rank a truncated search.
    pub fn compare_pair(
        plot: &ExpandedCanonicalPlot,
        host: &HostAdvertisement,
        bases: &[BaseImplementationId],
    ) -> Result<Option<NumericalComparison>, PlannerError> {
        let Some(scope) = closed_numerical_alternatives(plot)? else {
            return Ok(None);
        };
        if scope.demands.len() != 2 {
            return Ok(None);
        }
        let rows = eligible_rows(plot, host, &scope)?;
        if rows[0].offers.len() * rows[1].offers.len() > 32 {
            return Err(invalid(
                &scope.producer,
                "numerical pair comparison exceeds 32 assignments",
            ));
        }
        let mut comparison = NumericalComparison {
            plans: Vec::new(),
            exclusions: rows
                .iter()
                .map(|r| (r.endpoints.clone(), r.rejected.clone()))
                .collect(),
            failed: Vec::new(),
        };
        for a in &rows[0].offers {
            for b in &rows[1].offers {
                match assemble(plot, host, bases, &scope, &rows, &[a, b], true) {
                    Ok(plan) => {
                        if comparison.plans.iter().any(|p| p.plan_id == plan.plan_id) {
                            return Err(invalid(
                                &scope.producer,
                                "duplicate numerical Plan identity",
                            ));
                        }
                        comparison.plans.push(plan);
                    }
                    Err(reason) => comparison
                        .failed
                        .push(([a.capability_id.clone(), b.capability_id.clone()], reason)),
                }
            }
        }
        Ok(Some(comparison))
    }
}
