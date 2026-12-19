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
pub const GENERATED_SPEECH_COMMIT_ARTIFACT: &str = "conduit-std-host/generated-speech-commit@2";
pub const GENERATED_SPEECH_PUSH_OPERATION: &str = "conduit.host/generated-speech-push@1";
pub const GENERATED_SPEECH_DRAIN_OPERATION: &str = "conduit.host/generated-speech-drain@1";
pub const GENERATED_SPEECH_CLOSE_OPERATION: &str = "conduit.host/generated-speech-close@1";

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
    let operation = |id, input| HostCallRequirement {
        contract_id: HostCallContractId::from(id),
        target_kind: Some(kind_id(conduit_tongues::SPEAKABLE_TEXT_VALUE_KIND)),
        maximum_in_flight: 1,
        maximum_input_bytes: input,
        maximum_output_bytes: conduit_tongues::SPEECH_COMMIT_QUEUE_BYTES,
    };
    let mut offer = BackOfferBuilder::new(
        conduit_tongues::speech_commit_semantic_contract(),
        Back {
            capability_id: CapabilityId::from("std-generated-speech-commit-v2"),
            execution_profile_id: ExecutionProfileId::from(GENERATED_SPEECH_COMMIT_PROFILE),
            implementation_id: ImplementationId::from(GENERATED_SPEECH_COMMIT_IMPLEMENTATION),
            artifact_id: ArtifactId::from(GENERATED_SPEECH_COMMIT_ARTIFACT),
            host_calls: vec![
                operation(
                    GENERATED_SPEECH_PUSH_OPERATION,
                    conduit_tongues::MAXIMUM_PENDING_SPEECH_BYTES as u32,
                ),
                operation(
                    GENERATED_SPEECH_DRAIN_OPERATION,
                    conduit_tongues::MAXIMUM_PENDING_SPEECH_BYTES as u32,
                ),
                operation(
                    GENERATED_SPEECH_CLOSE_OPERATION,
                    conduit_tongues::MAXIMUM_PENDING_SPEECH_BYTES as u32,
                ),
            ],
            resource_requirements: Vec::new(),
            authority_requirements: Vec::new(),
        },
    )
    .build();
    offer.host_calls.sort();
    offer
}

pub const GENERATED_REPLY_SPEECH_COMMIT_IMPLEMENTATION: &str =
    "std/generated-reply-speech-commit@1";
pub const GENERATED_REPLY_SPEECH_PUSH_OPERATION: &str =
    "conduit.host/generated-reply-speech-push@1";
pub const GENERATED_REPLY_SPEECH_DRAIN_OPERATION: &str =
    "conduit.host/generated-reply-speech-drain@1";
pub const GENERATED_REPLY_SPEECH_CLOSE_OPERATION: &str =
    "conduit.host/generated-reply-speech-close@1";

pub fn generated_reply_speech_commit_offer() -> CapabilityOffer {
    let mut offer = BackOfferBuilder::new(
        conduit_tongues::speech_commit_streaming_replies_contract(),
        Back {
            capability_id: GENERATED_REPLY_SPEECH_COMMIT_IMPLEMENTATION.into(),
            execution_profile_id: "std/generated-reply-speech-commit-kernel@1".into(),
            implementation_id: GENERATED_REPLY_SPEECH_COMMIT_IMPLEMENTATION.into(),
            artifact_id: "conduit-std-host/generated-reply-speech-commit@1".into(),
            host_calls: [
                GENERATED_REPLY_SPEECH_PUSH_OPERATION,
                GENERATED_REPLY_SPEECH_DRAIN_OPERATION,
                GENERATED_REPLY_SPEECH_CLOSE_OPERATION,
            ]
            .into_iter()
            .map(|operation| HostCallRequirement {
                contract_id: operation.into(),
                target_kind: Some(kind_id(conduit_tongues::COMMITTED_REPLY_SPEECH_VALUE_KIND)),
                maximum_in_flight: 1,
                maximum_input_bytes: conduit_ai::MAXIMUM_GENERATED_REPLY_EVENT_BYTES as u32,
                maximum_output_bytes: conduit_tongues::MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES as u32,
            })
            .collect(),
            resource_requirements: Vec::new(),
            authority_requirements: Vec::new(),
        },
    )
    .build();
    offer.host_calls.sort();
    offer
}

pub const REPLY_SEGMENT_STD_IMPLEMENTATION: &str = "std/reply-segment@1";

pub fn reply_segment_std_offer() -> CapabilityOffer {
    BackOfferBuilder::new(
        conduit_tongues::reply_segment_contract(),
        Back {
            capability_id: REPLY_SEGMENT_STD_IMPLEMENTATION.into(),
            implementation_id: REPLY_SEGMENT_STD_IMPLEMENTATION.into(),
            execution_profile_id: "std/reply-segment-kernel@1".into(),
            artifact_id: "conduit-std-host/reply-segment@1".into(),
            host_calls: vec![],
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
