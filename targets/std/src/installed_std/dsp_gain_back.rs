//! Prepare the exact installed block gain Back selected by an ordinary Plan.
use super::back::{BackBudget, BackFactory, InstalledBack};
use super::dsp_gain_step::DspGainBack;
use conduit_core::{ConfigurationValue, PlannedGear};
use conduit_semantic_catalog::{
    prepare_dsp_source_package, PreparedDspGainBlock, AUDIO_RENDER_MAXIMUM_BLOCKS,
    DSP_DEMAND_PCM_BYTES, DSP_GAIN_KEY, DSP_GAIN_MAXIMUM_Q8,
};

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::DSP_GAIN_IMPLEMENTATION,
    budget,
    prepare,
};

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    let offer = conduit_std_offers::dsp_gain_offer();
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
        || !placement.host_calls.is_empty()
        || !placement.resources.is_empty()
        || !placement.authority.is_empty()
        || !placement.pool_references.is_empty()
        || !placement.realization_properties.is_empty()
        || !placement.realization_characteristics.is_empty()
        || !placement.terminal_transductions.is_empty()
    {
        return Err("DSP gain placement differs from its exact installed profile".into());
    }
    gain_configuration(placement)?;
    Ok(BackBudget {
        value_items: 2,
        value_bytes: 2 * DSP_DEMAND_PCM_BYTES,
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
    let block = PreparedDspGainBlock::prepare(&package, gain_configuration(placement)?)?;
    Ok(InstalledBack::DspGain(Box::new(DspGainBack::new(block))))
}

fn gain_configuration(placement: &PlannedGear) -> Result<u64, String> {
    match placement.configuration.as_slice() {
        [entry] if entry.key == DSP_GAIN_KEY => match &entry.value {
            ConfigurationValue::U64(gain) if *gain <= DSP_GAIN_MAXIMUM_Q8 => Ok(*gain),
            _ => Err("invalid DSP block gain-q8 value".into()),
        },
        _ => Err("expected exactly one DSP block gain-q8 value".into()),
    }
}
