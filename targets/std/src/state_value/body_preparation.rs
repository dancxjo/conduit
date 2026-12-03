//! A frozen initialized Source witness avoids rebuilding its State contract.
use super::*;
pub(crate) fn prepare(
    fragment: &conduit_core::PlanFragment,
    state: &conduit_plan_lowering::lowering::LoweredState,
    play: &conduit_core::ActivePlayIdentity,
    body: &str,
    values: &mut conduit_kernel::HostedValueStore,
    expected: &conduit_core::CapabilityOffer,
    configuration: &[conduit_core::ConfigurationEntry],
) -> Result<InstalledDurableStateBack, String> {
    let placement = fragment
        .placements
        .iter()
        .find(|gear| gear.gear_id == state.contract.gear_id)
        .ok_or("Body State witness owner absent")?;
    if placement.configuration != configuration
        || placement.kind_id != expected.kind_id
        || placement.kind_contract_revision != expected.kind_contract_revision
        || placement.capability_id != expected.capability_id
        || placement.execution_profile_id != expected.implementation.execution_profile_id
        || placement.implementation_id != expected.implementation.implementation_id
        || placement.artifact_id != expected.implementation.artifact_id
        || placement.inputs != expected.inputs
        || placement.outputs != expected.outputs
        || placement.semantic_contract != expected.semantic_contract
        || placement.limits != expected.limits
        || placement.host_calls != expected.host_calls
    {
        return Err("Body State differs from its initialized Source witness".into());
    }
    let maximum = configuration.iter().find_map(|entry| {
        if entry.key == "maximum-bytes" {
            if let conduit_core::ConfigurationValue::U64(value) = entry.value {
                return Some(value);
            }
        }
        None
    });
    if state.contract.state_id.as_str() != state.contract.gear_id.as_str()
        || state.contract.continuation != conduit_core::StateContinuation::ExternallyBounded
        || state.contract.lifetime != conduit_core::StateLifetime::Body
        || state.contract.retained.is_some()
        || maximum != Some(u64::from(state.contract.maximum_value_bytes))
    {
        return Err("Body State boundary differs from initialized configuration".into());
    }
    prepare_durable_state_inner(fragment, state, play, body, values, true)
}
