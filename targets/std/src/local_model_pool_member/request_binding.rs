//! Checked request preparation before native member resource admission.
//! This binds meaning and bytes, never selects a provider or changes the Plan.
use conduit_core::{
    CapabilityOffer, CheckedFront, ConfigurationEntry, ConfigurationValue, KindId, KindIdentity,
    PlanId, PlannedGear, PoolOperationId, PoolSelectionDisposition, PoolSelectionEvidence, PortId,
    SharedPoolId, SignId,
};
use conduit_planner::resource_cost::CostDemand;
use serde::{Deserialize, Serialize};

/// Content-free binding for one selected pool operation. It is correlation
/// evidence. The owner and worker must still establish ordinary admission.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalModelPoolDemand {
    plan: PlanId,
    pool: SharedPoolId,
    operation: PoolOperationId,
    realization: u16,
    selection_sign: SignId,
    kind: KindId,
    kind_revision: KindIdentity,
    input_port: PortId,
    input_kind: KindId,
    input_bytes: u32,
    input_digest: [u8; 32],
    configuration: Vec<ConfigurationEntry>,
}

impl LocalModelPoolDemand {
    /// Bind an atomic dispatch to the request shared by every compared
    /// realization. A capacity fallback can have no forecast, but still
    /// carries the checked request. No selection or reservation occurs here.
    pub fn from_dispatch(
        plan: &conduit_core::Plan,
        dispatch: &conduit_plan_lowering::shared_pool_runtime::CostAwareSharedPoolAdmissionOutcome,
        forecasts: &[conduit_planner::resource_cost::PoolForecastPreparationAccount],
        demand_identity: [u8; 32],
        demand: CostDemand<'_>,
    ) -> Result<Self, String> {
        use conduit_plan_lowering::shared_pool_runtime::SharedPoolAdmissionOutcome;
        let selection = &dispatch.account;
        selection
            .validate(plan)
            .map_err(|error| format!("validate local-model cost selection: {error:?}"))?;
        let SharedPoolAdmissionOutcome::Selected { member, evidence } = &dispatch.admission else {
            return Err("local-model dispatch did not admit a member".into());
        };
        if evidence != &selection.evidence
            || evidence.selected_realization != Some(member.placement.realization)
            || selection.demand != demand_identity
            || forecasts.len() != selection.sources.len()
        {
            return Err("local-model dispatch differs from the admitted operation".into());
        }
        let pool = plan.fragments[0]
            .shared_pools
            .iter()
            .find(|pool| pool.pool_id == evidence.pool_id)
            .ok_or("local-model pool missing from Plan")?;
        if demand.class().gear().checked_front() != pool.member_front {
            return Err("local-model request differs from the planned pool Fore".into());
        }
        let binding = Self::from_checked(evidence, demand)?;
        for source in &selection.sources {
            let forecast = forecasts
                .iter()
                .find(|forecast| forecast.binding.realization == source.realization)
                .ok_or("local-model dispatch is missing a forecast")?;
            binding.check_forecast(selection, forecast, demand)?;
        }
        Ok(binding)
    }

    /// Bind the exact request accounted for by the generic cost selector.
    /// This correlates a completed admission decision without reranking it.
    pub fn from_forecast(
        plan: &conduit_core::Plan,
        selection: &conduit_core::PoolCostSelectionAccount,
        forecast: &conduit_planner::resource_cost::PoolForecastPreparationAccount,
        demand: CostDemand<'_>,
    ) -> Result<Self, String> {
        selection
            .validate(plan)
            .map_err(|error| format!("validate local-model cost selection: {error:?}"))?;
        let binding = Self::from_checked(&selection.evidence, demand)?;
        if forecast.binding.realization != binding.realization {
            return Err("local-model forecast differs from the selected realization".into());
        }
        binding.check_forecast(selection, forecast, demand)?;
        Ok(binding)
    }

    fn check_forecast(
        &self,
        selection: &conduit_core::PoolCostSelectionAccount,
        forecast: &conduit_planner::resource_cost::PoolForecastPreparationAccount,
        demand: CostDemand<'_>,
    ) -> Result<(), String> {
        let [input] = forecast.inputs.as_slice() else {
            return Err("local-model forecast does not describe one input".into());
        };
        let same_work = match (&forecast.work, demand.work_estimate()) {
            (None, None) => true,
            (Some((metric, revision, maximum, units)), Some(work)) => {
                metric == work.metric_identity()
                    && *revision == work.metric_revision()
                    && *maximum == work.maximum_units()
                    && *units == work.units()
            }
            _ => false,
        };
        if !same_work
            || forecast.input_count != demand.inputs().len()
            || forecast.input_bytes != demand.input_bytes()
            || forecast.source.kind_id != self.kind
            || forecast.source.kind_contract_revision != self.kind_revision
            || forecast.binding.plan != self.plan
            || forecast.binding.pool != self.pool
            || forecast.binding.operation != self.operation
            || forecast.binding.demand != selection.demand
            || !selection
                .sources
                .iter()
                .any(|source| forecast.matches_pool_source(source))
            || forecast.configuration_digest
                != conduit_core::pool_operation_configuration_digest(&self.configuration)
            || input.port != self.input_port
            || input.kind != self.input_kind
            || input.bytes != self.input_bytes as usize
            || input.digest != self.input_digest
        {
            return Err("local-model request differs from the selected forecast".into());
        }
        Ok(())
    }

    pub fn from_checked(
        selection: &PoolSelectionEvidence,
        demand: CostDemand<'_>,
    ) -> Result<Self, String> {
        if selection.disposition != PoolSelectionDisposition::Selected {
            return Err("local-model demand requires an admitted selection".into());
        }
        let gear = demand.class().gear();
        let [input] = demand.inputs() else {
            return Err("local-model demand requires one checked input".into());
        };
        if gear.configuration.len() > 16 || !gear.terminal_transductions.is_empty() {
            return Err(
                "local-model demand requires a bounded ordinary generation contract".into(),
            );
        }
        Ok(Self {
            plan: selection.plan_id.clone(),
            pool: selection.pool_id.clone(),
            operation: selection.operation_id.clone(),
            realization: selection
                .selected_realization
                .ok_or("no selected pool realization")?,
            selection_sign: selection.sign_id.clone(),
            kind: gear.kind_id.clone(),
            kind_revision: gear.kind_contract_revision.clone(),
            input_port: input.port.clone(),
            input_kind: input.value.value_kind.clone(),
            input_bytes: u32::try_from(input.value.encoded.len())
                .map_err(|_| "local-model demand extent overflowed")?,
            input_digest: conduit_core::pool_operation_input_digest(&input.value.encoded),
            configuration: gear.configuration.clone(),
        })
    }

    pub(super) fn admit(
        &self,
        selection: &PoolSelectionEvidence,
        sealed_front: &CheckedFront,
        offer: &CapabilityOffer,
        limits: &conduit_ai::LlmWorkBounds,
        placement: &mut PlannedGear,
    ) -> Result<RequestBinding, String> {
        let [port] = offer.inputs.as_slice() else {
            return Err("selected local-model Back has no single input".into());
        };
        if selection.disposition != PoolSelectionDisposition::Selected
            || self.selection_sign != selection.sign_id
            || self.plan != selection.plan_id
            || self.pool != selection.pool_id
            || self.operation != selection.operation_id
            || Some(self.realization) != selection.selected_realization
            || self.kind != offer.kind_id
            || self.kind_revision != offer.kind_contract_revision
            || self.input_port != port.port_id
            || self.input_kind != port.value_kind
            || offer.checked_front() != *sealed_front
            || self.input_bytes as usize > conduit_planner::resource_cost::MAXIMUM_COST_INPUT_BYTES
        {
            return Err("local-model demand differs from the selected operation or Fore".into());
        }
        validate_work_bounds(
            &self.configuration,
            &offer.semantic_contract,
            &offer.startup_parameters,
            limits,
            self.input_bytes,
        )?;
        placement.configuration.clone_from(&self.configuration);
        placement
            .semantic_contract
            .clone_from(&offer.semantic_contract);
        Ok(RequestBinding {
            bytes: self.input_bytes,
            digest: self.input_digest,
        })
    }
}

pub(super) struct RequestBinding {
    bytes: u32,
    digest: [u8; 32],
}
impl RequestBinding {
    pub(super) fn admit(
        demand: CostDemand<'_>,
        sealed_front: &CheckedFront,
        offer: &CapabilityOffer,
        limits: &conduit_ai::LlmWorkBounds,
        placement: &mut PlannedGear,
    ) -> Result<Self, String> {
        let gear = demand.class().gear();
        if gear.checked_front() != *sealed_front
            || !gear.accepts_realization(offer)
            || gear.validate_constructed_semantic_contract().is_err()
            || gear.inputs.len() != 1
            || demand.inputs().len() != 1
            || demand.inputs()[0].port != &gear.inputs[0].port_id
        {
            return Err("local-model demand differs from the sealed Fore or selected Kind".into());
        }
        let value = demand.inputs()[0].value;
        let binding = Self {
            bytes: u32::try_from(value.encoded.len())
                .map_err(|_| "local-model demand extent overflowed")?,
            digest: conduit_core::pool_operation_input_digest(&value.encoded),
        };
        validate_work_bounds(
            &gear.configuration,
            &gear.semantic_contract,
            &gear.startup_parameters,
            limits,
            binding.bytes,
        )?;
        // Retain the checked meaning used by the forecast, not offer defaults.
        placement.configuration.clone_from(&gear.configuration);
        placement
            .semantic_contract
            .clone_from(&gear.semantic_contract);
        placement
            .terminal_transductions
            .clone_from(&gear.terminal_transductions);
        Ok(binding)
    }
    pub(super) fn matches(&self, identity: Option<(u32, [u8; 32])>) -> bool {
        identity == Some((self.bytes, self.digest))
    }
}

/// Validate configuration before reserving the selected provider. An exact
/// input fingerprint can be checked at delivery without retaining prompt bytes.
fn validate_work_bounds(
    configuration: &[conduit_core::ConfigurationEntry],
    semantic_contract: &conduit_core::KindSemanticContract,
    startup_parameters: &[conduit_core::FrontStartupParameter],
    limits: &conduit_ai::LlmWorkBounds,
    input_bytes: u32,
) -> Result<(), String> {
    // Local-model startup values are five bounded Count coordinates. Check
    // ordinary schema/type rules before retaining any caller-supplied value.
    if configuration.len() != semantic_contract.configuration.len() || configuration.len() > 16 {
        return Err("local-model demand configuration width changed".into());
    }
    for field in &semantic_contract.configuration {
        let mut matching = configuration.iter().filter(|entry| entry.key == field.key);
        let entry = matching
            .next()
            .ok_or("local-model demand configuration is incomplete")?;
        if matching.next().is_some()
            || !startup_parameters.iter().any(|parameter| {
                parameter.name == field.key && parameter.value_type == entry.value.semantic_kind()
            })
            || conduit_plot::validate_configuration_value(field, &entry.value).is_err()
        {
            return Err("local-model demand configuration is invalid".into());
        }
    }
    let count = |key: &str| -> Result<u64, String> {
        configuration
            .iter()
            .find_map(|entry| {
                (entry.key == key)
                    .then_some(&entry.value)
                    .and_then(|value| match value {
                        ConfigurationValue::U64(value) => Some(*value),
                        _ => None,
                    })
            })
            .ok_or_else(|| "local-model demand is missing an exact work bound".into())
    };
    let requested = [
        count("maximum-input-bytes")?,
        count("maximum-context-items")?,
        count("maximum-output-bytes")?,
        count("maximum-work-units")?,
        count("maximum-history-items")?,
    ];
    let offered = [
        limits.maximum_input_bytes(),
        limits.maximum_context_items(),
        limits.maximum_output_bytes(),
        limits.maximum_work_units(),
        limits.maximum_history_items(),
    ];
    if requested
        .iter()
        .zip(offered)
        .any(|(request, capacity)| *request > capacity)
        || u64::from(input_bytes) > requested[0]
    {
        return Err("local-model demand exceeds initialized work capacity".into());
    }
    Ok(())
}

#[cfg(test)]
#[path = "request_binding_tests.rs"]
mod tests;
