//! One finite response on the ordinary sealed Plan. The trusted owner supplies
//! reviewed bounds independently of forecasts, requests and wire offers. This
//! module checks scope and composes bounds. It cannot establish the truth of a
//! producer's analysis or turn an elapsed sample into a worst case.
use super::*;
use alloc::boxed::Box;
use conduit_core::{ConnectionId, HostAdvertisement, LineOffer, MonotonicDuration, PlanId, SignId};
use core::time::Duration;

mod coverage;

/// An estimate (even its upper percentile) has no worst-case value here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResponseBound {
    Unknown,
    EstimateOnly,
    WorstCase(MonotonicDuration),
}

/// One owner-reviewed interval per participating Host. Dispatch includes
/// setup, wake, scheduling, mandatory Signs and retirement, across the entire
/// response. Clock error and resolution are charged separately.
#[derive(Clone, Copy)]
pub struct ResponseHost<'a> {
    pub host: &'a HostAdvertisement,
    pub validity: &'a CostObservationWindow,
    pub dispatch: ResponseBound,
}

/// Totals for the exact Gear and finite demand, including every activation,
/// initialization, interference, Base calls and effect acknowledgments.
#[derive(Clone, Copy)]
pub struct ResponseOperation<'a> {
    pub demand: CostDemand<'a>,
    pub queue: ResponseBound,
    pub compute: ResponseBound,
}

/// Covers every delivery for this response, through the exact sealed queue,
/// including bounded backpressure, encoding, transport and acknowledgment.
/// Local delivery also requires an explicit bound.
#[derive(Clone, Copy)]
pub struct ResponseCord<'a> {
    pub connection: &'a ConnectionId,
    pub line: Option<&'a LineOffer>,
    pub delivery: ResponseBound,
}

/// Independently retained owner evidence, never a self-certified request.
/// The Plan binds source, checked/expanded meaning, executable, authority,
/// compute and resource reservations, queue limits and permitted Lines.
/// The owner must cover all schedules and inputs allowed for this one
/// response, including any downstream work beyond a submitted Flow prefix.
/// The Sign is for attribution only. No production issuer is assumed.
pub struct ResponseProfile<'a> {
    pub sign: &'a SignId,
    pub plan: &'a Plan,
    pub hosts: &'a [ResponseHost<'a>],
    /// In checked Gear order.
    pub operations: &'a [ResponseOperation<'a>],
    pub cords: &'a [ResponseCord<'a>],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseRefusal {
    PlanChanged,
    UnsupportedRealization,
    HostChanged,
    MissingCoverage,
    DemandChanged,
    ClockChanged,
    Stale,
    LineChanged,
    UnknownBound,
    EstimateOnly,
    InvalidBound,
    Overflow,
    DeadlineExceeded {
        required: Duration,
        deadline: Duration,
    },
}

/// Conservative sum, never a promise of parallel speedup.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResponseBreakdown {
    pub clock: Duration,
    pub dispatch: Duration,
    pub queue: Duration,
    pub compute: Duration,
    pub delivery: Duration,
    pub required: Duration,
}

#[derive(Debug, Default)]
pub struct ResponseChecks {
    pub missing: u32,
    pub refused: u32,
    pub first_refusal: Option<Box<(PlanId, ResponseRefusal)>>,
}

#[derive(Debug)]
pub enum ScopedResponseError {
    InvalidContract,
    AmbiguousEvidence,
    Placement {
        reason: GlobalPlacementRefusal,
        checks: ResponseChecks,
    },
}

#[derive(Debug)]
pub struct ScopedResponsePlacement {
    placement: GlobalPlacementResult,
    basis: SignId,
    budget: GlobalPlacementBudget,
    deadline: Duration,
    bound: ResponseBreakdown,
    checks: ResponseChecks,
}

// A presentation cannot pair a different Plan, budget or bound with this
// decision. Moving the Plan into an admission owner consumes the receipt.
impl ScopedResponsePlacement {
    pub fn placement(&self) -> &GlobalPlacementResult {
        &self.placement
    }
    pub fn basis(&self) -> &SignId {
        &self.basis
    }
    pub fn budget(&self) -> GlobalPlacementBudget {
        self.budget
    }
    pub fn deadline(&self) -> Duration {
        self.deadline
    }
    pub fn bound(&self) -> ResponseBreakdown {
        self.bound
    }
    pub fn checks(&self) -> &ResponseChecks {
        &self.checks
    }
    pub fn into_placement(self) -> GlobalPlacementResult {
        self.placement
    }
}

struct Gate<'a, 's> {
    inputs: CostPlanningInputs<'a, 's>,
    deadline: Duration,
    profiles: &'s [ResponseProfile<'s>],
    admitted: BTreeMap<PlanId, (SignId, ResponseBreakdown)>,
    checks: ResponseChecks,
}

impl DeadlineGate for Gate<'_, '_> {
    fn accepts(&mut self, plan: &Plan) -> bool {
        let Some(profile) = self
            .profiles
            .iter()
            .find(|p| p.plan.plan_id == plan.plan_id)
        else {
            self.checks.missing += 1;
            return false;
        };
        match coverage::check(profile, plan, self.inputs, self.deadline) {
            Ok(bound) => {
                self.admitted
                    .insert(plan.plan_id.clone(), (profile.sign.clone(), bound));
                true
            }
            Err(reason) => {
                self.checks.refused += 1;
                self.checks
                    .first_refusal
                    .get_or_insert_with(|| Box::new((plan.plan_id.clone(), reason)));
                false
            }
        }
    }
}

/// Only hard-admitted assignments with complete, current timing profiles
/// reach the existing forecast objective. Missing profiles never become cost
/// zero. The caller must recheck current facts and secure actual reservations
/// at admission. This historical result is not execution authority.
/// With incremental transfer forecasts the existing DAG objective ranks
/// survivors. Otherwise the score is the sum of operation forecasts only.
/// Neither scoring mode discharges a delivery bound.
pub fn plan_global_scoped_response<'a>(
    plot: &CheckedPlot,
    inputs: CostPlanningInputs<'a, '_>,
    budget: GlobalPlacementBudget,
    deadline: MonotonicDuration,
    profiles: &[ResponseProfile<'_>],
    transfer: Option<GlobalTransferInputs<'a>>,
    work: &mut ExactNumericWork,
) -> Result<ScopedResponsePlacement, ScopedResponseError> {
    use ScopedResponseError as E;
    if deadline.ticks() == 0
        || profiles.len() > deadline::MAXIMUM_BASES
        || inputs.operations.len() > MAXIMUM_COST_PLANNING_OPERATIONS
        || inputs
            .operations
            .iter()
            .any(|o| o.intent != crate::PerformanceIntent::BoundedResponse)
    {
        return Err(E::InvalidContract);
    }
    for (index, p) in profiles.iter().enumerate() {
        if p.sign.as_str().len() > MAXIMUM_COST_ID_BYTES
            || p.sign.as_str().trim().is_empty()
            || p.plan.plan_id.as_str().len() > MAXIMUM_COST_ID_BYTES
            || p.hosts.len() > MAXIMUM_COST_CANDIDATES
            || p.operations.len() > MAXIMUM_COST_PLANNING_OPERATIONS
            || p.cords.len() > crate::MAXIMUM_REALIZATION_DECISION_RECORDS
        {
            return Err(E::InvalidContract);
        }
        if profiles[..index]
            .iter()
            .any(|other| other.plan.plan_id == p.plan.plan_id || other.sign == p.sign)
        {
            return Err(E::AmbiguousEvidence);
        }
    }
    let deadline = coverage::duration(deadline);
    let mut gate = Gate {
        inputs,
        deadline,
        profiles,
        admitted: BTreeMap::new(),
        checks: ResponseChecks::default(),
    };
    let placement = match plan_global(
        plot,
        inputs,
        budget,
        if transfer.is_some() {
            GlobalPlacementObjective::CriticalPathFulfillmentTime
        } else {
            GlobalPlacementObjective::AggregateFulfillmentTime
        },
        transfer,
        Some(&mut gate),
        work,
    ) {
        Ok(value) => value,
        Err(reason) => {
            return Err(E::Placement {
                reason,
                checks: gate.checks,
            })
        }
    };
    let (basis, bound) = gate
        .admitted
        .remove(&placement.plan.plan_id)
        .ok_or(E::InvalidContract)?;
    Ok(ScopedResponsePlacement {
        placement,
        basis,
        budget,
        deadline,
        bound,
        checks: gate.checks,
    })
}
