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

fn close_profiles(
    contract: &conduit_core::KindSemanticContract,
) -> impl Iterator<Item = &conduit_core::TerminalTransductionProfile> {
    contract.laws.iter().filter_map(|law| match law {
        conduit_core::KindSemanticLaw::TerminalTransduction(profile) => Some(profile),
        _ => None,
    })
}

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
        || !p
            .terminal_transductions
            .iter()
            .eq(close_profiles(&offer.semantic_contract))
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

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_kernel::{scheduler::StepBack, HostedValueStore, PortId};

    #[test]
    fn installed_merge_funds_one_text_envelope_and_keeps_both_closes() {
        let offer = flow_merge_text_offer();
        let profiles = close_profiles(&offer.semantic_contract)
            .cloned()
            .collect::<Vec<_>>();
        assert_eq!(profiles.len(), 2);
        let mut planned = conduit_core::planned_gear_from_parts! {
            placement_id: "placement/text-merge".into(),
            gear_id: "merge".into(),
            kind_id: offer.kind_id,
            kind_contract_revision: offer.kind_contract_revision,
            execution_profile_id: offer.implementation.execution_profile_id,
            configuration: vec![],
            host_id: "host/std".into(),
            boot_id: "boot/std".into(),
            offer_generation: conduit_core::OfferGeneration(1),
            capability_id: offer.capability_id,
            implementation_id: offer.implementation.implementation_id,
            artifact_id: offer.implementation.artifact_id,
            base: None,
            realization_characteristics: vec![],
            limits: offer.limits,
            inputs: offer.inputs,
            outputs: offer.outputs,
            semantic_contract: offer.semantic_contract,
            terminal_transductions: profiles,
            host_calls: offer.host_calls,
            resources: vec![],
            authority: vec![],
            pool_references: vec![],
        };
        let factory = super::super::catalog::factory(&planned.implementation_id).unwrap();
        let budget = (factory.budget)(&planned).unwrap();
        assert_eq!(budget.value_items, 3);
        assert_eq!(budget.value_bytes, FLOW_MERGE_TEXT_MAXIMUM_BYTES * 3);
        assert_eq!(budget.maximum_value_bytes, FLOW_MERGE_TEXT_MAXIMUM_BYTES);
        assert_eq!(budget.host_requests, 0);
        let mut values = HostedValueStore::new(32, 256, 2048).unwrap();
        let driver = (factory.prepare)(&planned, &mut values).unwrap();
        let contracts = <InstalledBack as StepBack<2>>::terminal_transductions(&driver);
        assert_eq!(contracts[0].unwrap().input, PortId(0));
        assert_eq!(contracts[1].unwrap().input, PortId(1));
        planned.terminal_transductions.pop();
        assert!((factory.budget)(&planned).is_err());
        assert!((factory.prepare)(&planned, &mut values).is_err());
    }
}
