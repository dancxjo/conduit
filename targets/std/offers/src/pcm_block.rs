//! Allocation-free hosted PCM-block assembly.
use conduit_core::*;

pub const PCM16_BLOCK_IMPLEMENTATION: &str = "std/kernel-pcm16-block@1";
pub const PCM16_BLOCK_PROFILE: &str = "std/pcm16-block-prepared@1";
pub const PCM16_BLOCK_ARTIFACT: &str = "conduit-std-host/pcm16-block@1";

pub fn pcm16_block_offer() -> CapabilityOffer {
    BackOfferBuilder::new(
        conduit_semantic_catalog::pcm16_block_semantic_contract(),
        Back {
            capability_id: "std/pcm16-block@1".into(),
            execution_profile_id: PCM16_BLOCK_PROFILE.into(),
            implementation_id: PCM16_BLOCK_IMPLEMENTATION.into(),
            artifact_id: PCM16_BLOCK_ARTIFACT.into(),
            host_calls: vec![],
            resource_requirements: vec![],
            authority_requirements: vec![],
        },
    )
    .build()
}
