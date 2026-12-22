//! Install exact finite collection traversal from its selected Plan.
use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::*;
use conduit_data::FlowTraverseBack;

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::FLOW_TRAVERSE_IMPLEMENTATION,
    budget,
    prepare,
};

fn validated(
    placement: &PlannedGear,
) -> Result<(StructuredInfoType, u32, &CheckedValueContract), String> {
    let [configuration] = placement.configuration.as_slice() else {
        return Err("traversal needs an exact collection Type".into());
    };
    let ty = conduit_semantic_catalog::flow_traverse_type(&configuration.value)?;
    let [input, output] = placement.semantic_contract.value_contracts() else {
        return Err("traversal needs exact input and output envelopes".into());
    };
    let maximum = input.contract.maximum_bytes;
    let offer = conduit_std_offers::flow_traverse_offer(&ty, maximum, &output.contract)?;
    if configuration.key != "collection-type"
        || placement.kind_id != offer.kind_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.execution_profile_id != offer.implementation.execution_profile_id
        || placement.implementation_id != offer.implementation.implementation_id
        || placement.artifact_id != offer.implementation.artifact_id
        || placement.inputs != offer.inputs
        || placement.outputs != offer.outputs
        || placement.semantic_contract != offer.semantic_contract
        || placement.semantic_contract.configuration[0].default_value != configuration.value
        || !placement.host_calls.is_empty()
        || !placement.resources.is_empty()
        || !placement.authority.is_empty()
        || !placement.pool_references.is_empty()
    {
        return Err("planned traversal differs from its exact specialization".into());
    }
    Ok((ty, maximum, &output.contract))
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    let (ty, input, output) = validated(placement)?;
    let (_, maximum_items) = conduit_semantic_catalog::flow_traverse_shape(&ty)?;
    // Each item can produce an emission, delivery and commit receipt. Leave
    // room for the input admission and the terminal lifecycle events.
    let sign_items = maximum_items
        .checked_mul(6)
        .and_then(|items| items.checked_add(64))
        .ok_or("traversal Sign capacity exceeds the installed profile")?;
    Ok(BackBudget {
        value_items: 2,
        value_bytes: placement.limits.max_queue_bytes,
        host_requests: 0,
        sign_items,
        maximum_value_bytes: input.max(output.maximum_bytes),
    })
}

fn prepare(
    placement: &PlannedGear,
    _: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    let (ty, maximum, output) = validated(placement)?;
    let (_, capacity) = conduit_semantic_catalog::flow_traverse_shape(&ty)?;
    let operation = FlowTraverseBack::prepare(&ty, output.clone(), maximum, capacity.max(1))
        .map_err(|error| format!("prepare traversal: {error:?}"))?;
    Ok(InstalledBack::FlowTraverse(Box::new(operation)))
}
