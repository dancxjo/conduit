//! Exact hosted Backs for the shared semantic Chat Face.

use conduit_core::CapabilityOffer;

pub const NATIVE_CHAT_LITERAL_IMPLEMENTATION: &str = "std/boolean-literal@1";
pub const NATIVE_CHAT_CONNECTION_IMPLEMENTATION: &str = "std/chat-current-connection@1";

pub fn native_chat_face_offers() -> [CapabilityOffer; 3] {
    [
        native_chat_literal_offer(),
        native_chat_connection_offer(),
        native_chat_state_offer(),
    ]
}

pub fn native_chat_literal_offer() -> CapabilityOffer {
    conduit_semantic_catalog::realization_offer(
        conduit_semantic_catalog::bool_literal_contract(),
        conduit_semantic_catalog::VALUE_PRIMITIVE_CONTRACT_REVISION,
        conduit_semantic_catalog::RealizationOfferIdentity {
            capability: NATIVE_CHAT_LITERAL_IMPLEMENTATION,
            execution_profile: NATIVE_CHAT_LITERAL_IMPLEMENTATION,
            implementation: NATIVE_CHAT_LITERAL_IMPLEMENTATION,
            artifact: "conduit-std-host/boolean-literal@1",
        },
        Vec::new(),
        Vec::new(),
        Vec::new(),
    )
}

pub fn native_chat_connection_offer() -> CapabilityOffer {
    let mut offer = conduit_chat::browser_chat_family()
        .capabilities
        .into_iter()
        .find(|offer| offer.kind_id.as_str() == conduit_chat::CHAT_CURRENT_CONNECTION_KIND)
        .expect("catalogued current connection contract");
    offer.capability_id = NATIVE_CHAT_CONNECTION_IMPLEMENTATION.into();
    offer.implementation.implementation_id = NATIVE_CHAT_CONNECTION_IMPLEMENTATION.into();
    offer.implementation.execution_profile_id = NATIVE_CHAT_CONNECTION_IMPLEMENTATION.into();
    offer.implementation.artifact_id = "conduit-std-host/chat-current-connection@1".into();
    offer.host_calls.clear();
    offer
}

pub const NATIVE_CHAT_STATE_IMPLEMENTATION: &str = "std/chat-state@1";
const PROFILE: &str = "std/chat-state-kernel@1";
const ARTIFACT: &str = "conduit-std-host/chat-state@1";

pub fn native_chat_state_offer() -> CapabilityOffer {
    let mut offer = conduit_chat::chat_state_offer();
    offer.capability_id = "std/chat-state".into();
    offer.implementation.implementation_id = NATIVE_CHAT_STATE_IMPLEMENTATION.into();
    offer.implementation.execution_profile_id = PROFILE.into();
    offer.implementation.artifact_id = ARTIFACT.into();
    offer
}

pub const NATIVE_CHAT_AUTHORED_STATE_IMPLEMENTATION: &str = "std/chat-authored-state@1";

pub fn native_chat_authored_state_offer() -> CapabilityOffer {
    let mut offer = conduit_chat::chat_authored_state_offer();
    offer.capability_id = "std/chat-authored-state".into();
    offer.implementation.implementation_id = NATIVE_CHAT_AUTHORED_STATE_IMPLEMENTATION.into();
    offer.implementation.execution_profile_id = "std/chat-authored-state-kernel@1".into();
    offer.implementation.artifact_id = "conduit-std-host/chat-authored-state@1".into();
    offer
}

pub const NATIVE_CHAT_SUBMIT_IMPLEMENTATION: &str = "std/chat-submit@1";

pub fn native_chat_submit_offer() -> CapabilityOffer {
    let mut offer = conduit_chat::chat_submit_offer();
    offer.capability_id = "std/chat-submit".into();
    offer.implementation.implementation_id = NATIVE_CHAT_SUBMIT_IMPLEMENTATION.into();
    offer.implementation.artifact_id = "conduit-std-host/chat-submit@1".into();
    offer
}
