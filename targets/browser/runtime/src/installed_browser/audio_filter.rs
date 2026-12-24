//! Finite PCM one-pole filtering through exact admitted browser Host Calls.
use super::factory::{validate_placement, BrowserInstallation};
use super::BrowserBack;
use conduit_core::{ConfigurationValue, HostCallContractId, HostCallRequirement, PlannedGear};
use conduit_semantic_catalog::PreparedPcmLowPass;
pub(crate) const IMPLEMENTATION: &str = "browser/kernel-audio-low-pass-q14@1";
pub(crate) const FILTER_OPERATION: &str = "conduit.host/browser-audio-low-pass@1";
const BLOCK_BYTES: usize = conduit_semantic_catalog::AUDIO_CONTINUOUS_TONE_PCM_BLOCK_BYTES as usize;
pub(super) static INSTALLATION: BrowserInstallation = BrowserInstallation {
    implementation_id: IMPLEMENTATION,
    offer,
    prepare,
    perform: None,
};

fn offer() -> conduit_core::CapabilityOffer {
    conduit_semantic_catalog::realization_offer(
        conduit_semantic_catalog::pcm_low_pass_contract(),
        conduit_semantic_catalog::PCM_LOW_PASS_REVISION,
        conduit_semantic_catalog::RealizationOfferIdentity {
            capability: IMPLEMENTATION,
            execution_profile: IMPLEMENTATION,
            implementation: IMPLEMENTATION,
            artifact: "conduit-browser-runtime/audio-low-pass-q14@1",
        },
        vec![HostCallRequirement {
            contract_id: HostCallContractId::from(FILTER_OPERATION),
            target_kind: Some(conduit_core::kind_id(
                conduit_semantic_catalog::PCM_LOW_PASS_KIND,
            )),
            maximum_in_flight: 1,
            maximum_input_bytes: BLOCK_BYTES as u32,
            maximum_output_bytes: BLOCK_BYTES as u32,
        }],
        Vec::new(),
        Vec::new(),
    )
}
fn retention(placement: &PlannedGear) -> Result<u64, String> {
    validate_placement(placement, &offer())?;
    if let [entry] = placement.configuration.as_slice() {
        if let ConfigurationValue::U64(value) = entry.value {
            if entry.key == conduit_semantic_catalog::PCM_LOW_PASS_RETENTION
                && value <= conduit_semantic_catalog::PCM_LOW_PASS_MAX_RETENTION
            {
                return Ok(value);
            }
        }
    }
    Err("invalid one-pole retention".into())
}
fn prepare(
    placement: &PlannedGear,
    _: &mut conduit_kernel::HostedValueStore,
) -> Result<BrowserBack, String> {
    retention(placement)?;
    Ok(BrowserBack::unary(BLOCK_BYTES as u32, 1))
}
pub(crate) fn for_placement(
    placement: &PlannedGear,
) -> Result<Option<Box<PreparedPcmLowPass>>, String> {
    if placement.implementation_id.as_str() != IMPLEMENTATION {
        return Ok(None);
    }
    let weight = retention(placement)?;
    Ok(Some(Box::new(PreparedPcmLowPass::prepare_q14_block(
        weight,
    )?)))
}
