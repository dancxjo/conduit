use conduit_core::{
    ArtifactId, Back, BackOfferBuilder, CapabilityId, CapabilityOffer, ExecutionProfileId,
    HostCallContractId, HostCallRequirement, ImplementationId,
};

pub const BODY_CHAT_PROMPT_STD_IMPLEMENTATION: &str = "std/body-chat-prompt@3";
pub const BODY_CHAT_PROMPT_STD_PROFILE: &str = "std/body-chat-prompt-kernel@1";
pub const BODY_CHAT_PROMPT_STD_ARTIFACT: &str = "conduit-std-host/body-chat-prompt@3";
pub const BODY_CHAT_MESSAGE_OPERATION: &str = "conduit.host/body-chat-message@1";
pub const BODY_CHAT_RESPONSE_OPERATION: &str = "conduit.host/body-chat-response@1";
pub const BODY_CHAT_CONTEXT_OPERATION: &str = "conduit.host/body-chat-context@1";
pub const BODY_CONVERSATION_CONTEXT_STD_IMPLEMENTATION: &str = "std/body-conversation-context@2";
pub const BODY_CONVERSATION_CONTEXT_STD_PROFILE: &str = "std/body-conversation-context-kernel@1";
pub const BODY_CONVERSATION_CONTEXT_STD_ARTIFACT: &str =
    "conduit-std-host/body-conversation-context@2";
pub const BODY_CONVERSATION_CONTEXT_OPERATION: &str = "conduit.host/body-conversation-context@2";

pub fn body_chat_prompt_std_offer() -> CapabilityOffer {
    let contract = conduit_chat::body_chat_prompt_semantic_contract();
    let target_kind = contract.kind_id.clone();
    let operation = |id, input, output| HostCallRequirement {
        contract_id: HostCallContractId::from(id),
        target_kind: Some(target_kind.clone()),
        maximum_in_flight: 1,
        maximum_input_bytes: input,
        maximum_output_bytes: output,
    };
    BackOfferBuilder::new(
        contract,
        Back {
            capability_id: CapabilityId::from("body-chat-prompt"),
            execution_profile_id: ExecutionProfileId::from(BODY_CHAT_PROMPT_STD_PROFILE),
            implementation_id: ImplementationId::from(BODY_CHAT_PROMPT_STD_IMPLEMENTATION),
            artifact_id: ArtifactId::from(BODY_CHAT_PROMPT_STD_ARTIFACT),
            host_calls: vec![
                operation(
                    BODY_CHAT_CONTEXT_OPERATION,
                    conduit_chat::MAXIMUM_BODY_CHAT_CONTEXT_BYTES as u32,
                    0,
                ),
                operation(
                    BODY_CHAT_MESSAGE_OPERATION,
                    conduit_chat::BodyChatMessage::MAXIMUM_BYTES as u32,
                    conduit_chat::MAXIMUM_BODY_CHAT_PROMPT_BYTES as u32,
                ),
                operation(
                    BODY_CHAT_RESPONSE_OPERATION,
                    conduit_chat::BodyChatMessage::MAXIMUM_BYTES as u32,
                    conduit_chat::BodyChatMessage::MAXIMUM_BYTES as u32,
                ),
            ],
            resource_requirements: vec![],
            authority_requirements: vec![],
        },
    )
    .build()
}

pub fn body_conversation_context_std_offer() -> CapabilityOffer {
    let contract = conduit_chat::body_conversation_context_semantic_contract();
    let target_kind = contract.kind_id.clone();
    BackOfferBuilder::new(
        contract,
        Back {
            capability_id: CapabilityId::from("body-conversation-context"),
            execution_profile_id: ExecutionProfileId::from(BODY_CONVERSATION_CONTEXT_STD_PROFILE),
            implementation_id: ImplementationId::from(BODY_CONVERSATION_CONTEXT_STD_IMPLEMENTATION),
            artifact_id: ArtifactId::from(BODY_CONVERSATION_CONTEXT_STD_ARTIFACT),
            host_calls: vec![HostCallRequirement {
                contract_id: HostCallContractId::from(BODY_CONVERSATION_CONTEXT_OPERATION),
                target_kind: Some(target_kind),
                maximum_in_flight: 1,
                maximum_input_bytes: 0,
                maximum_output_bytes: conduit_chat::MAXIMUM_BODY_CHAT_CONTEXT_BYTES as u32,
            }],
            resource_requirements: vec![],
            authority_requirements: vec![],
        },
    )
    .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_preserve_body_chat_semantics_and_bounded_operations() {
        let prompt = body_chat_prompt_std_offer();
        let prompt_contract = conduit_chat::body_chat_prompt_semantic_contract();
        assert_eq!(
            prompt.kind_contract_revision,
            prompt_contract.kind_contract_revision
        );
        assert_eq!(prompt.inputs, prompt_contract.inputs);
        assert_eq!(prompt.outputs, prompt_contract.outputs);
        assert_eq!(prompt.limits, prompt_contract.limits);
        assert!(prompt.host_calls.iter().all(|call| {
            call.maximum_input_bytes <= prompt.limits.max_queue_bytes
                && call.maximum_output_bytes <= prompt.limits.max_queue_bytes
        }));
        let calls: Vec<_> = prompt
            .host_calls
            .iter()
            .map(|call| call.contract_id.as_str())
            .collect();
        assert_eq!(
            calls,
            [
                BODY_CHAT_CONTEXT_OPERATION,
                BODY_CHAT_MESSAGE_OPERATION,
                BODY_CHAT_RESPONSE_OPERATION,
            ],
        );

        let context = body_conversation_context_std_offer();
        let context_contract = conduit_chat::body_conversation_context_semantic_contract();
        assert_eq!(context.outputs, context_contract.outputs);
        assert_eq!(context.limits, context_contract.limits);
        assert_eq!(context.host_calls.len(), 1);
        assert!(prompt.authority_requirements.is_empty());
        assert!(context.authority_requirements.is_empty());
    }
}

pub const CHAT_SUBMIT_STD_IMPLEMENTATION: &str = "std/chat-submit@1";
pub const CHAT_SUBMIT_STD_MAXIMUM_TURNS: u32 = 256;

pub fn chat_submit_std_offer() -> CapabilityOffer {
    BackOfferBuilder::new(
        conduit_chat::chat_submit_semantic_contract(),
        Back {
            capability_id: "std-chat-submit".into(),
            execution_profile_id: "std/chat-submit-bounded-256@1".into(),
            implementation_id: CHAT_SUBMIT_STD_IMPLEMENTATION.into(),
            artifact_id: "conduit-std-host/chat-submit@1".into(),
            host_calls: Vec::new(),
            resource_requirements: Vec::new(),
            authority_requirements: Vec::new(),
        },
    )
    .build()
}

pub const CHAT_STATE_STD_IMPLEMENTATION: &str = "std/chat-state@1";
pub const CHAT_STATE_STD_MAXIMUM_UPDATES: u32 = CHAT_SUBMIT_STD_MAXIMUM_TURNS * 2 + 2;

pub fn chat_state_std_offer() -> CapabilityOffer {
    BackOfferBuilder::new(
        conduit_chat::chat_state_semantic_contract(),
        Back {
            capability_id: "std-chat-state".into(),
            execution_profile_id: "std/chat-state-bounded@1".into(),
            implementation_id: CHAT_STATE_STD_IMPLEMENTATION.into(),
            artifact_id: "conduit-std-host/chat-state@1".into(),
            host_calls: Vec::new(),
            resource_requirements: Vec::new(),
            authority_requirements: Vec::new(),
        },
    )
    .build()
}

pub const CHAT_CURRENT_CONNECTION_STD_IMPLEMENTATION: &str = "std/chat-current-connection@1";

pub fn chat_current_connection_std_offer() -> CapabilityOffer {
    BackOfferBuilder::new(
        conduit_chat::chat_current_connection_semantic_contract(),
        Back {
            capability_id: "std-chat-current-connection".into(),
            execution_profile_id: "std/chat-current-connection-kernel@1".into(),
            implementation_id: CHAT_CURRENT_CONNECTION_STD_IMPLEMENTATION.into(),
            artifact_id: "conduit-std-host/chat-current-connection@1".into(),
            host_calls: Vec::new(),
            resource_requirements: Vec::new(),
            authority_requirements: Vec::new(),
        },
    )
    .build()
}

pub const BOOL_LITERAL_STD_IMPLEMENTATION: &str = "std/kernel-boolean-literal@1";

pub fn bool_literal_std_offer() -> CapabilityOffer {
    conduit_semantic_catalog::realization_offer(
        conduit_semantic_catalog::bool_literal_contract(),
        conduit_semantic_catalog::VALUE_PRIMITIVE_CONTRACT_REVISION,
        conduit_semantic_catalog::RealizationOfferIdentity {
            capability: BOOL_LITERAL_STD_IMPLEMENTATION,
            execution_profile: BOOL_LITERAL_STD_IMPLEMENTATION,
            implementation: BOOL_LITERAL_STD_IMPLEMENTATION,
            artifact: "conduit-std-host/boolean-literal@1",
        },
        Vec::new(),
        Vec::new(),
        Vec::new(),
    )
}
