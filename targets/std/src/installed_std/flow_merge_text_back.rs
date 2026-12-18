//! Admit and prepare the shared finite merge without a platform substitute.
use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_composite::FlowMergeFiniteBack;
use conduit_core::{kind_id, PlannedGear, StructuredInfoType};
use conduit_std_offers::{
    flow_merge_text_offer, FLOW_MERGE_TEXT_IMPLEMENTATION, FLOW_MERGE_TEXT_MAXIMUM_BYTES,
};

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: FLOW_MERGE_TEXT_IMPLEMENTATION,
    budget,
    prepare,
};

fn budget(p: &PlannedGear) -> Result<BackBudget, String> {
    let offer = flow_merge_text_offer();
    if p.kind_id != offer.kind_id
        || p.kind_contract_revision != offer.kind_contract_revision
        || p.capability_id != offer.capability_id
        || p.implementation_id != offer.implementation.implementation_id
        || p.execution_profile_id != offer.implementation.execution_profile_id
        || p.artifact_id != offer.implementation.artifact_id
        || p.inputs != offer.inputs
        || p.outputs != offer.outputs
        || p.semantic_contract != offer.semantic_contract
        || p.limits != offer.limits
        || !p.configuration.is_empty()
        || p.base.is_some()
        || !p.host_calls.is_empty()
        || !p.resources.is_empty()
        || !p.authority.is_empty()
        || !p.pool_references.is_empty()
        || !p.realization_characteristics.is_empty()
        || !p.realization_properties.is_empty()
    {
        return Err("planned finite Text merge differs from the exact hosted offer".into());
    }
    Ok(BackBudget {
        value_items: 3,
        value_bytes: FLOW_MERGE_TEXT_MAXIMUM_BYTES * 3,
        maximum_value_bytes: FLOW_MERGE_TEXT_MAXIMUM_BYTES,
        host_requests: 0,
        sign_items: 32,
    })
}

fn prepare(
    placement: &PlannedGear,
    _: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    budget(placement)?;
    let schema = StructuredInfoType::leaf(kind_id(conduit_text::TEXT_VALUE_KIND))
        .map_err(|error| format!("prepare finite Text merge schema: {error:?}"))?;
    let back = FlowMergeFiniteBack::prepare(&schema, FLOW_MERGE_TEXT_MAXIMUM_BYTES)
        .map_err(|error| format!("prepare finite Text merge: {error:?}"))?;
    Ok(InstalledBack::FlowMergeText(back))
}
