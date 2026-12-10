use conduit_core::{Back, BackOfferBuilder, CapabilityOffer, Kind};

pub const EMPTY_FLOW_DRAIN_IMPLEMENTATION: &str = "std/drain-empty-flow@1";
pub const PLAYBACK_COMPLETION_DRAIN_IMPLEMENTATION: &str = "std/drain-playback-completions@1";

pub fn empty_flow_drain_offer() -> CapabilityOffer {
    offer(
        conduit_semantic_catalog::empty_flow_drain_contract(),
        EMPTY_FLOW_DRAIN_IMPLEMENTATION,
    )
}

pub fn playback_completion_drain_offer() -> CapabilityOffer {
    offer(
        conduit_semantic_catalog::playback_completion_drain_contract(),
        PLAYBACK_COMPLETION_DRAIN_IMPLEMENTATION,
    )
}

fn offer(kind: Kind, implementation: &str) -> CapabilityOffer {
    BackOfferBuilder::new(
        kind,
        Back {
            capability_id: implementation.into(),
            implementation_id: implementation.into(),
            execution_profile_id: "std/kernel-drain-flow@1".into(),
            artifact_id: "conduit-std-host/drain-flow@1".into(),
            host_calls: vec![],
            resource_requirements: vec![],
            authority_requirements: vec![],
        },
    )
    .build()
}
