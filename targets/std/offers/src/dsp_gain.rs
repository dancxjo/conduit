//! Installed block gain on the authored DSP package.
use conduit_core::*;

pub const DSP_GAIN_IMPLEMENTATION: &str = "std/kernel-dsp-gain-block@1";

pub fn dsp_gain_offer() -> CapabilityOffer {
    BackOfferBuilder::new(
        conduit_semantic_catalog::dsp_gain_semantic_contract(),
        Back {
            capability_id: "std/dsp-gain-block@1".into(),
            execution_profile_id: "std/dsp-gain-block-48khz-stereo@1".into(),
            implementation_id: DSP_GAIN_IMPLEMENTATION.into(),
            artifact_id: "conduit-std-host/dsp-gain-block@1".into(),
            host_calls: vec![],
            resource_requirements: vec![],
            authority_requirements: vec![],
        },
    )
    .build()
}
