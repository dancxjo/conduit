//! Select the exact schema and prepare the shared one-Value lift.
use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::*;

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::FLOW_SINGLETON_IMPLEMENTATION,
    budget,
    prepare,
};

fn validate(gear: &PlannedGear) -> Result<(StructuredInfoType, CheckedValueContract), String> {
    let [configuration] = gear.configuration.as_slice() else {
        return Err("singleton needs one exact schema".into());
    };
    let schema = conduit_semantic_catalog::flow_singleton_configured_schema(configuration)?;
    let [input, _] = gear.semantic_contract.value_contracts() else {
        return Err("singleton needs exact Value and Flow contracts".into());
    };
    let offer = conduit_std_offers::flow_singleton_offer(&input.contract, &schema)?;
    if gear.kind_id != offer.kind_id
        || gear.kind_contract_revision != offer.kind_contract_revision
        || gear.capability_id != offer.capability_id
        || gear.execution_profile_id != offer.implementation.execution_profile_id
        || gear.implementation_id != offer.implementation.implementation_id
        || gear.artifact_id != offer.implementation.artifact_id
        || gear.inputs != offer.inputs
        || gear.outputs != offer.outputs
        || gear.semantic_contract != offer.semantic_contract
        || gear.limits != offer.limits
        || gear.semantic_contract.configuration[0].default_value != configuration.value
        || !gear.host_calls.is_empty()
        || gear.base.is_some()
        || !gear.resources.is_empty()
        || !gear.authority.is_empty()
        || !gear.pool_references.is_empty()
        || !gear.realization_properties.is_empty()
        || !gear.realization_characteristics.is_empty()
    {
        return Err("singleton differs from its selected realization".into());
    }
    Ok((schema, input.contract.clone()))
}
fn budget(gear: &PlannedGear) -> Result<BackBudget, String> {
    let (_, contract) = validate(gear)?;
    Ok(BackBudget {
        value_items: 0,
        value_bytes: 0,
        maximum_value_bytes: contract.maximum_bytes,
        host_requests: 0,
        sign_items: 16,
    })
}
fn prepare(
    gear: &PlannedGear,
    _: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    let (schema, contract) = validate(gear)?;
    let operation = conduit_composite::FlowSingletonBack::prepare_for_contract(&schema, &contract)
        .map_err(|error| format!("prepare singleton: {error:?}"))?;
    Ok(InstalledBack::FlowSingleton(Box::new(operation)))
}
