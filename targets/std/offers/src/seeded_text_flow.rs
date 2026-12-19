//! Exact hosted offer for the shared bounded seeded Text Flow.
use conduit_core::{Back, BackOfferBuilder, CapabilityOffer};

pub const SEEDED_TEXT_FLOW_IMPLEMENTATION: &str = "std/kernel-seeded-text-flow@1";

pub fn seeded_text_flow_offer() -> CapabilityOffer {
    BackOfferBuilder::new(
        conduit_semantic_catalog::seeded_text_flow_semantic_contract(),
        Back {
            capability_id: "seeded-text-flow".into(),
            execution_profile_id: "conduit.std/seeded-text-flow@1".into(),
            implementation_id: SEEDED_TEXT_FLOW_IMPLEMENTATION.into(),
            artifact_id: "conduit-composite/seeded-state@1".into(),
            host_calls: Vec::new(),
            resource_requirements: Vec::new(),
            authority_requirements: Vec::new(),
        },
    )
    .build()
}
