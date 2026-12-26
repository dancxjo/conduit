//! Demand-specific forecast custody to the existing sealed pool handoff.
//! All prediction arithmetic and provider-state validation happen outside Play.
use super::{
    CostCalibrationRevision, CostDemand, CostEvidenceRefusal, CostExecutionObservation,
    CostForecastStages, CostSourceAttribution, CostedForecast,
};
use alloc::vec::Vec;
use conduit_core::{
    ArtifactId, CostExecutionCondition, ExactNumericWork, ExactRational, HostAdvertisement, KindId,
    MonotonicInstant, Plan, PlanId, PoolCostCalibrationRevision, PoolCostPreparation,
    PoolCostPreparationRefusal, PoolOperationId, PortId, PreparedPoolCost, QuantityRole,
    RationalQuantity, SharedPoolId, SignId, Unit,
};

pub struct PoolForecastPreparation<'a, 'current> {
    pub plan: &'current Plan,
    pub fragment_index: usize,
    pub pool: &'current SharedPoolId,
    pub operation: &'current PoolOperationId,
    /// The admitted operation owner's identity, not a user workload-class label.
    pub demand_identity: [u8; 32],
    pub realization: u16,
    pub request: CostDemand<'a>,
    pub forecast: &'a CostedForecast<'a>,
    pub current_host: &'current HostAdvertisement,
    pub current_calibration: CostCalibrationRevision<'current>,
    pub now: &'current MonotonicInstant,
    pub current_execution: Option<&'current CostExecutionObservation<'current>>,
    /// Explicit error budget in the common seconds coordinate.
    pub tolerance: RationalQuantity,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PoolForecastPreparationRefusal {
    Forecast(CostEvidenceRefusal),
    Preparation(PoolCostPreparationRefusal),
}
impl From<CostEvidenceRefusal> for PoolForecastPreparationRefusal {
    fn from(value: CostEvidenceRefusal) -> Self {
        Self::Forecast(value)
    }
}
impl From<PoolCostPreparationRefusal> for PoolForecastPreparationRefusal {
    fn from(value: PoolCostPreparationRefusal) -> Self {
        Self::Preparation(value)
    }
}
/// Exact operation owner that admitted this forecast's demand and realization.
/// This is correlation for retained inspection, not authority to schedule work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolForecastBinding {
    pub plan: PlanId,
    pub pool: SharedPoolId,
    pub operation: PoolOperationId,
    pub demand: [u8; 32],
    pub realization: u16,
}

/// Bounded request identity without retaining prompt or other input contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolForecastInput {
    pub port: PortId,
    pub kind: KindId,
    pub bytes: usize,
    pub digest: [u8; 32],
}

/// Owned explanation retains stages and sources without canonical input bytes.
#[derive(Debug)]
pub struct PoolForecastPreparationAccount {
    pub binding: PoolForecastBinding,
    pub configuration_digest: [u8; 32],
    pub source: CostSourceAttribution,
    pub calibration: Option<CostSourceAttribution>,
    pub calibration_condition: Option<CostExecutionCondition>,
    pub execution_assumption: Option<(CostSourceAttribution, CostExecutionCondition)>,
    pub current_execution: Option<(CostSourceAttribution, CostExecutionCondition)>,
    pub stages: CostForecastStages,
    pub lower_seconds: ExactRational,
    pub upper_seconds: ExactRational,
    pub inputs: Vec<PoolForecastInput>,
    pub input_count: usize,
    pub input_bytes: usize,
    /// Metric identity, revision, admitted maximum, actual owner-derived amount.
    pub work: Option<(ArtifactId, u64, u64, u64)>,
}
impl PoolForecastPreparationAccount {
    /// Correlate the original prediction with its retained pool receipt.
    /// Supporting evidence may narrow the observation window. This check
    /// establishes neither current availability nor execution authority.
    pub fn matches_pool_source(&self, s: &conduit_core::PoolCostSourceReceipt) -> bool {
        let a = &self.source;
        let extra = self.calibration.as_ref();
        let historical = self.execution_assumption.as_ref();
        let expected = historical
            .map(|(_, condition)| *condition)
            .or(self.calibration_condition);
        // The execution sample at dispatch may be newer than at preparation.
        // Only the historical assumptions belong to the forecast receipt.
        let signs = supporting_signs(
            &a.sign_id,
            extra.map(|c| &c.sign_id),
            historical.map(|(h, _)| &h.sign_id),
        );
        let Ok((observed, expires)) = effective_window(&a.window, extra.map(|c| &c.window)) else {
            return false;
        };
        self.binding.realization == s.realization
            && extra.is_some() == self.calibration_condition.is_some()
            && expected == s.expected_execution
            && signs.eq(&s.supporting_signs)
            && observed == &s.observed
            && expires == &s.expires
            && s.duration.source().unit() == Unit::resolve("s").expect("builtin Time Unit")
            && s.duration.source().coordinate() == self.upper_seconds
            && a.host_id == s.host
            && a.boot_id == s.boot
            && a.offer_generation == s.generation
            && a.host_profile == s.host_profile
            && a.capability_id == s.capability
            && a.kind_id == s.kind
            && a.kind_contract_revision == s.kind_contract
            && a.implementation_id == s.implementation
            && a.implementation_artifact == s.artifact
            && a.execution_profile_id == s.execution_profile
            && a.resource == s.resource
            && a.sign_id == s.sign
            && a.calibration_identity == *s.calibration.identity()
            && a.calibration_revision == s.calibration.revision()
    }
}

fn effective_window<'a>(
    primary: &'a super::CostObservationWindow,
    calibration: Option<&'a super::CostObservationWindow>,
) -> Result<(&'a MonotonicInstant, &'a MonotonicInstant), CostEvidenceRefusal> {
    let mut observed = primary.observed();
    let mut expires = primary.expires();
    if let Some(extra) = calibration {
        if extra.observed().clock() != observed.clock() {
            return Err(CostEvidenceRefusal::ClockQualityChanged);
        }
        if extra.observed().ticks() > observed.ticks() {
            observed = extra.observed();
        }
        if extra.expires().ticks() < expires.ticks() {
            expires = extra.expires();
        }
    }
    Ok((observed, expires))
}

fn supporting_signs<'a>(
    primary: &'a SignId,
    calibration: Option<&'a SignId>,
    historical: Option<&'a SignId>,
) -> impl Iterator<Item = &'a SignId> {
    calibration
        .filter(|s| *s != primary)
        .into_iter()
        .chain(historical.filter(|s| *s != primary && Some(*s) != calibration))
}

pub struct PreparedPoolForecast<'a> {
    pub cost: PreparedPoolCost<'a>,
    pub account: PoolForecastPreparationAccount,
}

pub fn prepare_pool_cost_forecast<'a>(
    input: PoolForecastPreparation<'a, '_>,
    work: &mut ExactNumericWork,
) -> Result<PreparedPoolForecast<'a>, PoolForecastPreparationRefusal> {
    prepare_inner(input, work, None)
}

pub fn prepare_admitted_pool_cost_forecast<'a>(
    input: PoolForecastPreparation<'a, '_>,
    work: &mut ExactNumericWork,
    owner: &conduit_core::PreparedPoolEnvelope,
) -> Result<PreparedPoolForecast<'a>, PoolForecastPreparationRefusal> {
    prepare_inner(input, work, Some(owner))
}

fn prepare_inner<'a>(
    input: PoolForecastPreparation<'a, '_>,
    work: &mut ExactNumericWork,
    owner: Option<&conduit_core::PreparedPoolEnvelope>,
) -> Result<PreparedPoolForecast<'a>, PoolForecastPreparationRefusal> {
    let forecast = input.forecast;
    // Neither an opaque key nor a request's preferred class can replace exact
    // checked meaning, owner codec/metric revision, work extent and inputs.
    forecast.demand().validate_match(input.request)?;
    forecast.validate_for_execution(
        input.current_host,
        input.current_calibration,
        input.now,
        input.current_execution,
    )?;
    let pool = if let Some(o) = owner {
        if !o.matches(input.plan, input.fragment_index, input.pool) {
            return Err(PoolCostPreparationRefusal::InvalidPlan.into());
        }
        o.pool()
    } else {
        input
            .plan
            .fragments
            .get(input.fragment_index)
            .and_then(|fragment| {
                fragment
                    .shared_pools
                    .iter()
                    .find(|pool| &pool.pool_id == input.pool)
            })
            .ok_or(PoolCostPreparationRefusal::PoolMissing)?
    };
    if input.request.class().gear().checked_front() != pool.member_front {
        return Err(PoolCostPreparationRefusal::IncompatibleFront.into());
    }
    let source = forecast.source();
    let (observed, expires) = effective_window(
        source.window(),
        forecast.calibration().map(|c| c.source().window()),
    )?;
    // An expired historical condition sample remains explanatory evidence.
    // It cannot supply freshness in place of current_execution.
    let supporting_signs = supporting_signs(
        source.sign(),
        forecast.calibration().map(|c| c.source().sign()),
        forecast.execution_assumption().map(|e| e.source().sign()),
    )
    .cloned()
    .collect::<Vec<_>>();
    let revision = PoolCostCalibrationRevision::new(
        source.calibration().identity().clone(),
        source.calibration().revision(),
    )?;
    let duration = RationalQuantity::new(
        forecast.upper_seconds(),
        Unit::resolve("s").expect("reviewed builtin Time Unit"),
        QuantityRole::Linear,
    )
    .map_err(CostEvidenceRefusal::from)?;
    let preparation = PoolCostPreparation {
        plan: input.plan,
        fragment_index: input.fragment_index,
        pool: input.pool,
        operation: input.operation,
        demand: input.demand_identity,
        realization: input.realization,
        host: source.host(),
        offer: source.offer(),
        resource: source.resource(),
        calibration: &revision,
        expected_execution: forecast.expected_execution_condition(),
        sign: source.sign(),
        supporting_signs: &supporting_signs,
        observed,
        expires,
        evaluated_at: input.now,
        duration,
        tolerance: input.tolerance,
    };
    let cost = match owner {
        Some(o) => PreparedPoolCost::prepare_admitted(preparation, work, o),
        None => PreparedPoolCost::prepare(preparation, work),
    }?;
    Ok(PreparedPoolForecast {
        cost,
        account: PoolForecastPreparationAccount {
            binding: PoolForecastBinding {
                plan: input.plan.plan_id.clone(),
                pool: input.pool.clone(),
                operation: input.operation.clone(),
                demand: input.demand_identity,
                realization: input.realization,
            },
            configuration_digest: conduit_core::pool_operation_configuration_digest(
                &input.request.class().gear().configuration,
            ),
            source: CostSourceAttribution::from_source(source),
            calibration: forecast
                .calibration()
                .map(|c| CostSourceAttribution::from_source(c.source())),
            calibration_condition: forecast.calibration().map(|c| c.condition()),
            execution_assumption: forecast.execution_assumption().map(|e| {
                (
                    CostSourceAttribution::from_source(e.source()),
                    e.condition(),
                )
            }),
            current_execution: input
                .current_execution
                .filter(|_| forecast.expected_execution_condition().is_some())
                .map(|e| {
                    (
                        CostSourceAttribution::from_source(e.source()),
                        e.condition(),
                    )
                }),
            stages: forecast.forecast().stages(),
            lower_seconds: forecast.lower_seconds(),
            upper_seconds: forecast.upper_seconds(),
            inputs: input
                .request
                .inputs()
                .iter()
                .map(|input| PoolForecastInput {
                    port: input.port.clone(),
                    kind: input.value.value_kind.clone(),
                    bytes: input.value.encoded.len(),
                    digest: conduit_core::pool_operation_input_digest(&input.value.encoded),
                })
                .collect(),
            input_count: input.request.inputs().len(),
            input_bytes: input.request.input_bytes(),
            work: input.request.work_estimate().map(|w| {
                (
                    w.metric_identity().clone(),
                    w.metric_revision(),
                    w.maximum_units(),
                    w.units(),
                )
            }),
        },
    })
}
