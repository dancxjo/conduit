//! Exact finite demand custody before a forecast can affect preference.
use super::{
    CostEvidenceRefusal as Refusal, CostEvidenceSource, CostWorkClass, FulfillmentCostForecast,
};
use conduit_core::{FrontValueLocation, PortId, PortTemporal, ValuePayload};
use conduit_plot::CheckedGear;

pub const MAXIMUM_COST_INPUTS: usize = 32;
pub const MAXIMUM_COST_INPUT_BYTES: usize = 65_536;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CostInput<'a> {
    pub port: &'a PortId,
    pub value: &'a ValuePayload,
}
/// Exact finite input sequence, not a user-selected workload-class label or raw
/// rate. Forecast reuse requires identical checked meaning and input bytes.
/// Flow inputs describe this finite submitted prefix, not the whole stream.
#[derive(Clone, Copy)]
pub struct CostDemand<'a> {
    class: CostWorkClass<'a>,
    inputs: &'a [CostInput<'a>],
    bytes: usize,
    work_estimate: Option<super::CostWorkEstimate<'a>>,
    codec_basis:
        [Option<(&'a conduit_core::KindId, &'a conduit_core::ArtifactId)>; MAXIMUM_COST_INPUTS],
}
impl<'a> CostDemand<'a> {
    pub fn admit(gear: &'a CheckedGear, inputs: &'a [CostInput<'a>]) -> Result<Self, Refusal> {
        Self::admit_with_structured(gear, inputs, &[])
    }
    /// Catalogue schemas are prepared once outside Play. The demand retains
    /// only canonical input custody, and existing Fore refinements still apply.
    pub fn admit_with_structured(
        gear: &'a CheckedGear,
        inputs: &'a [CostInput<'a>],
        schemas: &[super::CostStructuredInputSchema],
    ) -> Result<Self, Refusal> {
        Self::admit_with_catalog(gear, inputs, schemas, &[])
    }
    /// Codec entries come from the admitted semantic catalogue, independently
    /// of request data. Owner decoding occurs outside Play and never replaces
    /// hard requirements or the Gear's exact Fore refinements.
    pub fn admit_with_catalog(
        gear: &'a CheckedGear,
        inputs: &'a [CostInput<'a>],
        schemas: &[super::CostStructuredInputSchema],
        codecs: &[super::CostInputCodec<'a>],
    ) -> Result<Self, Refusal> {
        if schemas.len() > MAXIMUM_COST_INPUTS
            || codecs.len() > MAXIMUM_COST_INPUTS
            || schemas.len() + codecs.len() > MAXIMUM_COST_INPUTS
        {
            return Err(Refusal::InputLimit);
        }
        for (index, codec) in codecs.iter().enumerate() {
            if codecs[..index]
                .iter()
                .any(|previous| previous.kind() == codec.kind())
                || schemas.iter().any(|schema| schema.kind() == codec.kind())
            {
                return Err(Refusal::AmbiguousEvidence);
            }
        }
        for (index, schema) in schemas.iter().enumerate() {
            if schemas[..index]
                .iter()
                .any(|previous| previous.kind() == schema.kind())
            {
                return Err(Refusal::AmbiguousEvidence);
            }
        }
        if inputs.len() > MAXIMUM_COST_INPUTS {
            return Err(Refusal::InputLimit);
        }
        let bytes = inputs
            .iter()
            .try_fold(0usize, |sum, input| {
                sum.checked_add(input.value.encoded.len())
            })
            .ok_or(Refusal::InputLimit)?;
        if bytes > MAXIMUM_COST_INPUT_BYTES {
            return Err(Refusal::InputLimit);
        }
        let mut codec_basis = [None; MAXIMUM_COST_INPUTS];
        for (index, input) in inputs.iter().enumerate() {
            let port = gear
                .inputs
                .iter()
                .find(|port| &port.port_id == input.port)
                .ok_or(Refusal::InvalidWorkInput)?;
            if port.value_kind != input.value.value_kind {
                return Err(Refusal::InvalidWorkInput);
            }
            let schema = schemas
                .iter()
                .find(|schema| schema.kind() == &port.value_kind);
            let codec = codecs.iter().find(|codec| codec.kind() == &port.value_kind);
            if let Some(schema) = schema {
                schema.validate(input.value)?;
            } else if let Some(codec) = codec {
                codec.validate(input.value)?;
                codec_basis[index] = Some((codec.kind(), codec.revision()));
            } else if !super::structured_input::known_leaf(port.value_kind.as_str()) {
                return Err(Refusal::InvalidWorkInput);
            }
            let contract = gear
                .semantic_contract
                .value_contracts()
                .iter()
                .find(|contract| {
                    contract.location == FrontValueLocation::Input(input.port.clone())
                });
            let valid = if let Some(contract) = contract {
                contract.contract.value_kind == input.value.value_kind
                    && contract.contract.validate(&input.value.encoded).is_ok()
            } else if schema.is_some() || codec.is_some() {
                true // structured/owner canonical validation completed above
            } else {
                conduit_core::validate_primitive_info(
                    input.value.value_kind.as_str(),
                    &input.value.encoded,
                )
                .is_ok()
            };
            if !valid {
                return Err(Refusal::InvalidWorkInput);
            }
        }
        // A Value or Current input is one complete input, never a missing value
        // silently treated as a zero-size job. Flow cardinality remains explicit.
        for port in &gear.inputs {
            if !matches!(port.temporal, PortTemporal::Flow { .. })
                && inputs
                    .iter()
                    .filter(|input| input.port == &port.port_id)
                    .count()
                    != 1
            {
                return Err(Refusal::InvalidWorkInput);
            }
        }
        Ok(Self {
            class: CostWorkClass::from_checked_gear(gear),
            inputs,
            bytes,
            work_estimate: None,
            codec_basis,
        })
    }
    pub const fn class(self) -> CostWorkClass<'a> {
        self.class
    }
    pub const fn inputs(self) -> &'a [CostInput<'a>] {
        self.inputs
    }
    pub const fn input_bytes(self) -> usize {
        self.bytes
    }
    /// Catalogue-owned work derivation is admitted once, independently of a
    /// request's preferred class or implementation. Forecast reuse fences it.
    pub fn with_work_metric(mut self, metric: &super::CostWorkMetric<'a>) -> Result<Self, Refusal> {
        if self.work_estimate.is_some() {
            return Err(Refusal::AmbiguousEvidence);
        }
        self.work_estimate = Some(metric.measure(self)?);
        Ok(self)
    }
    pub const fn work_estimate(self) -> Option<super::CostWorkEstimate<'a>> {
        self.work_estimate
    }
    pub fn validate_match(self, demand: Self) -> Result<(), Refusal> {
        self.class.validate_demand(demand.class.gear())?;
        if self.codec_basis != demand.codec_basis {
            return Err(Refusal::InputCodecChanged);
        }
        match (self.work_estimate, demand.work_estimate) {
            (Some(left), Some(right)) => left.validate_match(right)?,
            (None, None) => {}
            _ => return Err(Refusal::WorkMetricChanged),
        }
        if self.inputs != demand.inputs {
            return Err(Refusal::WorkExtentChanged);
        }
        Ok(())
    }
}
/// Forecast for precisely the admitted demand. The source must have been
/// admitted by the producer-trust boundary; this wrapper creates no authority.
pub struct CostedForecast<'a> {
    source: &'a CostEvidenceSource<'a>,
    demand: CostDemand<'a>,
    forecast: &'a FulfillmentCostForecast,
    calibration: Option<&'a super::CostCalibrationEstimate<'a>>,
    service_basis: Option<super::CostDurationRange>,
    execution_assumption: Option<&'a super::CostExecutionObservation<'a>>,
}
// Evidence diagnostics expose size and scope, not prompt/input contents or a
// repeated copy of the complete advertised inventory.
impl core::fmt::Debug for CostDemand<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("CostDemand")
            .field("kind", &self.class.gear().kind_id)
            .field("contract", &self.class.gear().kind_contract_revision)
            .field("input_count", &self.inputs.len())
            .field("input_bytes", &self.bytes)
            .field("work_estimate", &self.work_estimate)
            .finish()
    }
}
impl core::fmt::Debug for CostedForecast<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("CostedForecast")
            .field("host", &self.source.host().host_id)
            .field("boot", &self.source.host().boot_id)
            .field("capability", &self.source.offer().capability_id)
            .field("sign", &self.source.sign())
            .field("calibration", &self.source.calibration())
            .field("demand", &self.demand)
            .field("lower_seconds", &self.lower_seconds())
            .field("upper_seconds", &self.upper_seconds())
            .field("calibrated_estimate", &self.calibration)
            .field("service_per_work_unit", &self.service_basis)
            .finish()
    }
}
impl<'a> CostedForecast<'a> {
    pub fn bind(
        source: &'a CostEvidenceSource<'a>,
        demand: CostDemand<'a>,
        forecast: &'a FulfillmentCostForecast,
    ) -> Result<Self, Refusal> {
        demand.class.validate_source(source)?;
        Ok(Self {
            source,
            demand,
            forecast,
            calibration: None,
            service_basis: None,
            execution_assumption: None,
        })
    }
    pub(super) fn with_service_basis(mut self, basis: super::CostDurationRange) -> Self {
        self.service_basis = Some(basis);
        self
    }
    pub const fn service_basis(&self) -> Option<super::CostDurationRange> {
        self.service_basis
    }
    pub fn source(&self) -> &'a CostEvidenceSource<'a> {
        self.source
    }
    pub const fn demand(&self) -> CostDemand<'a> {
        self.demand
    }
    pub const fn forecast(&self) -> &'a FulfillmentCostForecast {
        self.forecast
    }
    /// Preserve the original stage account separately from the calibrated mean
    /// estimate. The extra source is revalidated again at actual selection.
    pub fn with_calibration(
        self,
        estimate: &'a super::CostCalibrationEstimate<'a>,
        condition: super::CostExecutionCondition,
        now: &conduit_core::MonotonicInstant,
    ) -> Result<Self, Refusal> {
        if estimate.completion_record().scope() != super::CostCalibrationScope::Fulfillment {
            return Err(Refusal::CalibrationScopeChanged);
        }
        self.attach_calibration(estimate, condition, now)
    }

    /// Replace only service and recompute the total with the current setup,
    /// queue and transfer. Keep the measurement coupled to its checked demand.
    pub fn prepare_service_calibration(
        self,
        estimate: &'a super::CostCalibrationEstimate<'a>,
        condition: super::CostExecutionCondition,
        now: &conduit_core::MonotonicInstant,
        work: &mut conduit_core::ExactNumericWork,
    ) -> Result<PreparedServiceCalibration<'a>, Refusal> {
        if estimate.completion_record().scope() != super::CostCalibrationScope::Service {
            return Err(Refusal::CalibrationScopeChanged);
        }
        let bound = self.attach_calibration(estimate, condition, now)?;
        let mut stages = bound.forecast.stages();
        stages.service = Some(estimate.duration());
        Ok(PreparedServiceCalibration {
            bound,
            fulfillment: FulfillmentCostForecast::sequential(stages, work)?,
        })
    }

    fn attach_calibration(
        mut self,
        estimate: &'a super::CostCalibrationEstimate<'a>,
        condition: super::CostExecutionCondition,
        now: &conduit_core::MonotonicInstant,
    ) -> Result<Self, Refusal> {
        estimate.validate_use(self.source, self.demand, condition, now)?;
        if self
            .execution_assumption
            .is_some_and(|observation| observation.condition() != condition)
        {
            return Err(Refusal::ExecutionConditionChanged);
        }
        self.calibration = Some(estimate);
        Ok(self)
    }
    /// Bind the producer's sampled execution assumption to this exact subject.
    /// This retained sample is historical; actual use requires a separately
    /// supplied current observation in the planning context.
    pub fn with_execution_assumption(
        mut self,
        observation: &'a super::CostExecutionObservation<'a>,
    ) -> Result<Self, Refusal> {
        observation.matches_subject(self.source)?;
        if self
            .calibration
            .is_some_and(|estimate| estimate.condition() != observation.condition())
        {
            return Err(Refusal::ExecutionConditionChanged);
        }
        self.execution_assumption = Some(observation);
        Ok(self)
    }
    pub fn execution_assumption(&self) -> Option<&'a super::CostExecutionObservation<'a>> {
        self.execution_assumption
    }
    pub fn expected_execution_condition(&self) -> Option<super::CostExecutionCondition> {
        self.execution_assumption
            .map(|sample| sample.condition())
            .or_else(|| self.calibration.map(|estimate| estimate.condition()))
    }
    /// Recheck current execution state at selection, never using a request's
    /// warm flag or the calibration's old completion as current residency.
    pub fn validate_for_execution(
        &self,
        host: &conduit_core::HostAdvertisement,
        revision: super::CostCalibrationRevision<'_>,
        now: &conduit_core::MonotonicInstant,
        current: Option<&super::CostExecutionObservation<'_>>,
    ) -> Result<(), Refusal> {
        self.validate_at(host, revision, now)?;
        let expected = self.expected_execution_condition();
        if let Some(expected) = expected {
            let observation = current.ok_or(Refusal::MissingExecutionObservation)?;
            observation.matches_subject(self.source)?;
            observation.source().validate_at(host, revision, now)?;
            if expected != observation.condition() {
                return Err(Refusal::ExecutionConditionChanged);
            }
            if let Some(estimate) = self.calibration {
                estimate.validate_use(self.source, self.demand, observation.condition(), now)?;
            }
        }
        Ok(())
    }
    pub fn calibration(&self) -> Option<&'a super::CostCalibrationEstimate<'a>> {
        self.calibration
    }
    pub fn lower_seconds(&self) -> conduit_core::ExactRational {
        self.calibration
            .filter(|e| e.completion_record().scope() == super::CostCalibrationScope::Fulfillment)
            .map_or_else(
                || self.forecast.lower_seconds(),
                |estimate| estimate.duration().lower().seconds(),
            )
    }
    pub fn upper_seconds(&self) -> conduit_core::ExactRational {
        self.calibration
            .filter(|e| e.completion_record().scope() == super::CostCalibrationScope::Fulfillment)
            .map_or_else(
                || self.forecast.upper_seconds(),
                |estimate| estimate.duration().upper().seconds(),
            )
    }
    pub fn validate_at(
        &self,
        host: &conduit_core::HostAdvertisement,
        revision: super::CostCalibrationRevision<'_>,
        now: &conduit_core::MonotonicInstant,
    ) -> Result<(), Refusal> {
        self.source.validate_at(host, revision, now)?;
        if let Some(estimate) = self.calibration {
            estimate.source().validate_at(host, revision, now)?;
        }
        Ok(())
    }
}

/// Numeric storage lives outside Play. The service interval is a measured
/// total for this demand, so it cannot serve as a per-unit service rate.
pub struct PreparedServiceCalibration<'a> {
    bound: CostedForecast<'a>,
    fulfillment: FulfillmentCostForecast,
}
impl PreparedServiceCalibration<'_> {
    pub fn bind(&self) -> CostedForecast<'_> {
        CostedForecast {
            source: self.bound.source,
            demand: self.bound.demand,
            forecast: &self.fulfillment,
            calibration: self.bound.calibration,
            execution_assumption: self.bound.execution_assumption,
            service_basis: None,
        }
    }
}
