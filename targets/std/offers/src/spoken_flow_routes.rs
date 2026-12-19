//! Ordinary typed forwarding Backs for cross-Host spoken presentation.
use conduit_core::{kind_id, Back, BackOfferBuilder, CapabilityOffer, CheckedValueContract, Kind};

pub const SPOKEN_SEGMENT_FORWARD_KIND: &str = "speech/forward-committed-reply";
pub const PLAYBACK_RECEIPT_FORWARD_KIND: &str = "audio/forward-reply-playback-completion";
pub const SPOKEN_SEGMENT_FORWARD_IMPLEMENTATION: &str = "std/forward-committed-reply@1";
pub const PLAYBACK_RECEIPT_FORWARD_IMPLEMENTATION: &str = "std/forward-reply-playback-completion@1";

pub fn spoken_segment_forward_contract() -> Kind {
    forward(
        SPOKEN_SEGMENT_FORWARD_KIND,
        conduit_tongues::COMMITTED_REPLY_SPEECH_VALUE_KIND,
        conduit_tongues::MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES as u32,
    )
}

pub fn playback_receipt_forward_contract() -> Kind {
    forward(
        PLAYBACK_RECEIPT_FORWARD_KIND,
        conduit_audio::REPLY_PLAYBACK_COMPLETION_VALUE_KIND,
        conduit_audio::REPLY_PLAYBACK_COMPLETION_BYTES as u32,
    )
}

fn forward(identity: &str, value_kind: &str, maximum_bytes: u32) -> Kind {
    let value = CheckedValueContract::new(kind_id(value_kind), maximum_bytes, vec![])
        .expect("bounded forwarding payload");
    conduit_semantic_catalog::flow_forward_contract(identity, &value)
        .expect("bounded forwarding Fore")
}

pub fn spoken_segment_forward_offer() -> CapabilityOffer {
    offer(
        spoken_segment_forward_contract(),
        SPOKEN_SEGMENT_FORWARD_IMPLEMENTATION,
    )
}

pub fn playback_receipt_forward_offer() -> CapabilityOffer {
    offer(
        playback_receipt_forward_contract(),
        PLAYBACK_RECEIPT_FORWARD_IMPLEMENTATION,
    )
}

fn offer(contract: Kind, implementation: &str) -> CapabilityOffer {
    BackOfferBuilder::new(
        contract,
        Back {
            capability_id: implementation.into(),
            execution_profile_id: "std/flow-forward@1".into(),
            implementation_id: implementation.into(),
            artifact_id: "conduit-std-host/flow-forward@1".into(),
            host_calls: vec![],
            resource_requirements: vec![],
            authority_requirements: vec![],
        },
    )
    .build()
}
