//! Prepare the exact installed render-demand Back selected by an ordinary Plan.
use super::back::{BackBudget, BackFactory, InstalledBack};
use crate::flow_activation::PreparedDspDemandBack;
use conduit_core::PlannedGear;
use conduit_semantic_catalog::{
    prepare_dsp_source_package, PreparedDspPcmBlock, AUDIO_RENDER_BLOCK_FRAMES,
    AUDIO_RENDER_MAXIMUM_BLOCKS, DSP_DEMAND_PCM_BYTES,
};

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::DSP_DEMAND_IMPLEMENTATION,
    budget,
    prepare,
};

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    let offer = conduit_std_offers::dsp_demand_offer();
    if placement.kind_id != offer.kind_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.capability_id != offer.capability_id
        || placement.execution_profile_id != offer.implementation.execution_profile_id
        || placement.implementation_id != offer.implementation.implementation_id
        || placement.artifact_id != offer.implementation.artifact_id
        || placement.inputs != offer.inputs
        || placement.outputs != offer.outputs
        || placement.semantic_contract != offer.semantic_contract
        || placement.limits != offer.limits
        || placement.base.is_some()
        || !placement.configuration.is_empty()
        || !placement.host_calls.is_empty()
        || !placement.resources.is_empty()
        || !placement.authority.is_empty()
        || !placement.pool_references.is_empty()
        || !placement.realization_properties.is_empty()
        || !placement.realization_characteristics.is_empty()
        || !placement.terminal_transductions.is_empty()
    {
        return Err("DSP demand placement differs from its exact installed profile".into());
    }
    Ok(BackBudget {
        value_items: 2,
        value_bytes: DSP_DEMAND_PCM_BYTES + conduit_audio::AUDIO_RENDER_DEMAND_ENCODED_LEN as u32,
        maximum_value_bytes: DSP_DEMAND_PCM_BYTES,
        host_requests: 0,
        sign_items: 16 * AUDIO_RENDER_MAXIMUM_BLOCKS + 16,
    })
}

fn prepare(
    placement: &PlannedGear,
    _: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    budget(placement)?;
    let package = prepare_dsp_source_package()?;
    let block = PreparedDspPcmBlock::prepare_installed(&package)?;
    Ok(InstalledBack::DspDemand(Box::new(
        PreparedDspDemandBack::new(block, AUDIO_RENDER_BLOCK_FRAMES)?,
    )))
}
