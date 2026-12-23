//! Installed render-demand instrument on the authored DSP package.
use conduit_core::*;

pub const DSP_DEMAND_IMPLEMENTATION: &str = "std/kernel-dsp-render-periodic@1";

pub fn dsp_demand_offer() -> CapabilityOffer {
    BackOfferBuilder::new(
        conduit_semantic_catalog::dsp_demand_semantic_contract(),
        Back {
            capability_id: "std/dsp-render-periodic@1".into(),
            execution_profile_id: "std/dsp-render-periodic-48khz-stereo@1".into(),
            implementation_id: DSP_DEMAND_IMPLEMENTATION.into(),
            artifact_id: "conduit-std-host/dsp-render-periodic@1".into(),
            host_calls: vec![],
            resource_requirements: vec![],
            authority_requirements: vec![],
        },
    )
    .build()
}
