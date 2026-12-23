//! Prepare the exact hosted PCM block profile selected by the Plan.
use super::PreparedPcm16BlockBack;
use conduit_composite::{KernelOperationBudget, KernelOperationFactory};
use conduit_core::{ConfigurationValue, ImplementationId, PlannedGear};
use conduit_kernel::{scheduler::StepBack, HostedValueStore};
use conduit_plan_lowering::lowering::FIXED_KERNEL_STORAGE_PORTS_PER_NODE;
use conduit_semantic_catalog::{PCM16_BLOCK_KIND, PCM16_BLOCK_MAXIMUM_BYTES, PCM16_BLOCK_REVISION};

pub struct Pcm16BlockFactory;

pub(crate) fn prepared(placement: &PlannedGear) -> Result<PreparedPcm16BlockBack, String> {
    let expected = conduit_std_offers::pcm16_block_offer();
    if placement.kind_id.as_str() != PCM16_BLOCK_KIND
        || placement.kind_contract_revision.as_str() != PCM16_BLOCK_REVISION
        || placement.capability_id != expected.capability_id
        || placement.execution_profile_id != expected.implementation.execution_profile_id
        || placement.implementation_id != expected.implementation.implementation_id
        || placement.artifact_id != expected.implementation.artifact_id
        || placement.inputs != expected.inputs
        || placement.outputs != expected.outputs
        || placement.semantic_contract != expected.semantic_contract
        || placement.limits != expected.limits
        || placement.base.is_some()
        || !placement.host_calls.is_empty()
        || !placement.resources.is_empty()
        || !placement.authority.is_empty()
        || !placement.pool_references.is_empty()
        || !placement.realization_properties.is_empty()
        || !placement.realization_characteristics.is_empty()
        || !placement.terminal_transductions.is_empty()
    {
        return Err("PCM block placement differs from its exact prepared profile".into());
    }
    if placement.configuration.len() != 4 {
        return Err("PCM block placement requires four configuration values".into());
    }
    let integer = |name: &str| match placement
        .configuration
        .iter()
        .find(|entry| entry.key == name)
    {
        Some(entry) => match entry.value {
            ConfigurationValue::U64(value) => Ok(value),
            _ => Err(format!("invalid PCM block configuration for {name}")),
        },
        None => Err(format!("missing PCM block configuration for {name}")),
    };
    PreparedPcm16BlockBack::prepare(
        u16::try_from(integer("block-frames")?).map_err(|_| "invalid PCM block size")?,
        integer("clock-id")?,
        integer("start-frame")?,
        integer("maximum-frames")?,
    )
}

impl KernelOperationFactory for Pcm16BlockFactory {
    fn implementation_id(&self) -> &ImplementationId {
        static ID: std::sync::OnceLock<ImplementationId> = std::sync::OnceLock::new();
        ID.get_or_init(|| conduit_std_offers::PCM16_BLOCK_IMPLEMENTATION.into())
    }

    fn budget(&self, placement: &PlannedGear) -> Result<KernelOperationBudget, String> {
        prepared(placement)?;
        Ok(KernelOperationBudget {
            value_items: 2,
            value_bytes: 4 + PCM16_BLOCK_MAXIMUM_BYTES,
            maximum_value_bytes: PCM16_BLOCK_MAXIMUM_BYTES,
            host_requests: 0,
            sign_items: 4,
        })
    }

    fn prepare(
        &self,
        placement: &PlannedGear,
        _: &mut HostedValueStore,
    ) -> Result<Box<dyn StepBack<FIXED_KERNEL_STORAGE_PORTS_PER_NODE> + Send>, String> {
        Ok(Box::new(prepared(placement)?))
    }
}
