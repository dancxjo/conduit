//! Exact std realizations for the two irreversible conversation commit boundaries.

use conduit_core::{
    kind_id, ArtifactId, Back, BackOfferBuilder, CapabilityId, CapabilityOffer, ExecutionProfileId,
    HostCallContractId, HostCallRequirement, ImplementationId,
};

pub const RECOGNIZED_TURN_COMMIT_PROFILE: &str = "std/recognized-turn-commit-kernel@1";
pub const RECOGNIZED_TURN_COMMIT_IMPLEMENTATION: &str = "std/recognized-turn-commit@1";
pub const RECOGNIZED_TURN_COMMIT_ARTIFACT: &str = "conduit-std-host/recognized-turn-commit@1";
pub const RECOGNIZED_TURN_COMMIT_OPERATION: &str = "conduit.host/recognized-turn-commit@1";

pub const GENERATED_SPEECH_COMMIT_PROFILE: &str = "std/generated-speech-commit-kernel@2";
pub const GENERATED_SPEECH_COMMIT_IMPLEMENTATION: &str = "std/generated-speech-commit@2";
pub const GENERATED_SPEECH_COMMIT_TURNS_IMPLEMENTATION: &str =
    "std/generated-speech-commit-turns@1";
pub const GENERATED_SPEECH_COMMIT_ARTIFACT: &str = "conduit-std-host/generated-speech-commit@2";
pub const GENERATED_SPEECH_PUSH_OPERATION: &str = "conduit.host/generated-speech-push@1";
pub const GENERATED_SPEECH_DRAIN_OPERATION: &str = "conduit.host/generated-speech-drain@1";
pub const GENERATED_SPEECH_CLOSE_OPERATION: &str = "conduit.host/generated-speech-close@1";

pub const COMMITTED_CHAT_TURNS_FACE_IMPLEMENTATION: &str = "std/committed-chat-turns-face@1";
pub const COMMITTED_CHAT_FACE_IMPLEMENTATION: &str = "std/committed-chat-face@2";

/// Resident conversation Backs that require no independently selected equipment.
pub fn resident_chat_processing_offers() -> [CapabilityOffer; 4] {
    [
        crate::body_chat_turn_prompt_std_offer(),
        generated_speech_commit_turns_offer(),
        committed_chat_turns_face_offer(),
        completed_turn_text_offer(),
    ]
}

pub const COMPLETED_TURN_TEXT_IMPLEMENTATION: &str = "std/completed-turns-to-text@1";

pub fn completed_turn_text_offer() -> CapabilityOffer {
    BackOfferBuilder::new(
        conduit_ai::generated_turns_to_text_contract().into_semantic_capability_contract(),
        Back {
            capability_id: "std-completed-turns-to-text-v1".into(),
            execution_profile_id: "std/completed-turns-to-text-kernel@1".into(),
            implementation_id: COMPLETED_TURN_TEXT_IMPLEMENTATION.into(),
            artifact_id: "conduit-std-host/completed-turns-to-text@1".into(),
            host_calls: vec![],
            resource_requirements: vec![],
            authority_requirements: vec![],
        },
    )
    .build()
}

pub fn committed_chat_face_offer() -> CapabilityOffer {
    chat_face_offer(
        conduit_chat::committed_chat_face_contract(
            conduit_tongues::CHAT_MESSAGE_VALUE_KIND,
            conduit_tongues::SPEAKABLE_TEXT_VALUE_KIND,
        ),
        "std-committed-chat-face-v2",
        COMMITTED_CHAT_FACE_IMPLEMENTATION,
        "conduit-std-host/committed-chat-face@2",
    )
}

pub fn committed_chat_turns_face_offer() -> CapabilityOffer {
    chat_face_offer(
        conduit_chat::committed_chat_turns_face_contract(
            conduit_tongues::CHAT_MESSAGE_VALUE_KIND,
            conduit_tongues::COMMITTED_TURN_SPEECH_VALUE_KIND,
        ),
        "std-committed-chat-turns-face-v1",
        COMMITTED_CHAT_TURNS_FACE_IMPLEMENTATION,
        "conduit-std-host/committed-chat-turns-face@1",
    )
}

fn chat_face_offer(
    kind: conduit_core::Kind,
    capability: &str,
    implementation: &str,
    artifact: &str,
) -> CapabilityOffer {
    BackOfferBuilder::new(
        kind,
        Back {
            capability_id: CapabilityId::from(capability),
            execution_profile_id: ExecutionProfileId::from("std/committed-chat-face-kernel@2"),
            implementation_id: ImplementationId::from(implementation),
            artifact_id: ArtifactId::from(artifact),
            host_calls: vec![],
            resource_requirements: vec![],
            authority_requirements: vec![],
        },
    )
    .build()
}

pub fn recognized_turn_commit_offer() -> CapabilityOffer {
    BackOfferBuilder::new(
        conduit_tongues::committed_recognition_turn_contract().into_semantic_capability_contract(),
        Back {
            capability_id: CapabilityId::from("std-recognized-turn-commit-v1"),
            execution_profile_id: ExecutionProfileId::from(RECOGNIZED_TURN_COMMIT_PROFILE),
            implementation_id: ImplementationId::from(RECOGNIZED_TURN_COMMIT_IMPLEMENTATION),
            artifact_id: ArtifactId::from(RECOGNIZED_TURN_COMMIT_ARTIFACT),
            host_calls: vec![HostCallRequirement {
                contract_id: HostCallContractId::from(RECOGNIZED_TURN_COMMIT_OPERATION),
                target_kind: Some(kind_id(conduit_tongues::CHAT_MESSAGE_VALUE_KIND)),
                maximum_in_flight: 1,
                maximum_input_bytes: conduit_tongues::MAXIMUM_RECOGNITION_EVENT_BYTES as u32,
                maximum_output_bytes: conduit_tongues::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES as u32,
            }],
            resource_requirements: Vec::new(),
            authority_requirements: Vec::new(),
        },
    )
    .build()
}

pub fn generated_speech_commit_offer() -> CapabilityOffer {
    speech_commit_offer(false)
}

pub fn generated_speech_commit_turns_offer() -> CapabilityOffer {
    speech_commit_offer(true)
}

fn speech_commit_offer(turns: bool) -> CapabilityOffer {
    let (contract, capability, implementation, artifact, maximum_input) = if turns {
        (
            conduit_tongues::speech_commit_turns_contract(),
            "std-generated-speech-commit-turns-v1",
            GENERATED_SPEECH_COMMIT_TURNS_IMPLEMENTATION,
            "conduit-std-host/generated-speech-commit-turns@1",
            conduit_ai::MAXIMUM_GENERATED_TURN_EVENT_BYTES as u32,
        )
    } else {
        (
            conduit_tongues::speech_commit_semantic_contract(),
            "std-generated-speech-commit-v2",
            GENERATED_SPEECH_COMMIT_IMPLEMENTATION,
            GENERATED_SPEECH_COMMIT_ARTIFACT,
            conduit_tongues::MAXIMUM_PENDING_SPEECH_BYTES as u32,
        )
    };
    let output = contract.outputs[0].value_kind.clone();
    let operation = |id, input| HostCallRequirement {
        contract_id: HostCallContractId::from(id),
        target_kind: Some(output.clone()),
        maximum_in_flight: 1,
        maximum_input_bytes: input,
        maximum_output_bytes: conduit_tongues::SPEECH_COMMIT_QUEUE_BYTES,
    };
    let mut offer = BackOfferBuilder::new(
        contract,
        Back {
            capability_id: CapabilityId::from(capability),
            execution_profile_id: ExecutionProfileId::from(GENERATED_SPEECH_COMMIT_PROFILE),
            implementation_id: ImplementationId::from(implementation),
            artifact_id: ArtifactId::from(artifact),
            host_calls: vec![
                operation(GENERATED_SPEECH_PUSH_OPERATION, maximum_input),
                operation(GENERATED_SPEECH_DRAIN_OPERATION, maximum_input),
                operation(GENERATED_SPEECH_CLOSE_OPERATION, maximum_input),
            ],
            resource_requirements: Vec::new(),
            authority_requirements: Vec::new(),
        },
    )
    .build();
    offer.host_calls.sort();
    offer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_commit_covers_its_exact_semantic_text_envelope() {
        let offer = generated_speech_commit_offer();
        assert_eq!(
            offer.kind_contract_revision.as_str(),
            "conduit.speech/commit-generated-text@2"
        );
        let front = offer.checked_front();
        let contract = front
            .value_contract(&conduit_core::FrontValueLocation::Input(
                conduit_core::port_id("generated"),
            ))
            .unwrap();
        assert!(contract.validate(&vec![b'x'; 1024]).is_ok());
        assert!(contract.validate(&vec![b'x'; 1025]).is_err());
        assert!(offer
            .host_calls
            .iter()
            .all(|call| call.maximum_input_bytes == 1024));
        assert!(offer.host_calls.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn commit_offers_preserve_portable_fronts_and_finite_host_calls() {
        let recognized = recognized_turn_commit_offer();
        let recognized_contract = conduit_tongues::committed_recognition_turn_contract();
        assert_eq!(recognized.kind_id, recognized_contract.kind_id);
        assert_eq!(recognized.inputs, recognized_contract.inputs);
        assert_eq!(recognized.outputs, recognized_contract.outputs);
        assert_eq!(recognized.limits, recognized_contract.limits);
        assert_eq!(recognized.host_calls.len(), 1);
        let generated = generated_speech_commit_offer();
        let generated_contract = conduit_tongues::speech_commit_contract();
        assert_eq!(generated.kind_id, generated_contract.kind_id);
        assert_eq!(generated.inputs, generated_contract.inputs);
        assert_eq!(generated.outputs, generated_contract.outputs);
        assert_eq!(generated.limits, generated_contract.limits);
        assert_eq!(generated.host_calls.len(), 3);
        assert!(generated
            .host_calls
            .iter()
            .all(|operation| operation.maximum_in_flight == 1));
    }
}
