//! Exact hosted projection from a recognition result to bounded text.

use conduit_core::{
    ArtifactId, Back, BackOfferBuilder, CapabilityId, CapabilityOffer, ExecutionProfileId,
    HostCallContractId, HostCallRequirement, ImplementationId, ResourceRequirement, kind_id,
    resource_requirement,
};

pub const WHISPER_SPEECH_PROFILE: &str = "std/whisper-s16le-16000-mono@1";
pub const WHISPER_SPEECH_IMPLEMENTATION: &str = "std/hosted-whisper-speech@2";
pub const WHISPER_SPEECH_ARTIFACT: &str = "conduit-std-host/whisper-speech@2";
pub const WHISPER_SPEECH_OPERATION: &str = "conduit.host/whisper-speech-recognize@1";
pub const WHISPER_PROCESS_RESOURCE_CLASS: &str = "conduit.resource/whisper-process-slot@1";
pub const WHISPER_CLIP_SPEECH_PROFILE: &str = "std/whisper-clip-s16le-16000-mono@1";
pub const WHISPER_CLIP_SPEECH_IMPLEMENTATION: &str = "std/hosted-whisper-clip-speech@2";
pub const WHISPER_CLIP_SPEECH_ARTIFACT: &str = "conduit-std-host/whisper-clip-speech@2";
pub const WHISPER_CLIP_SPEECH_OPERATION: &str = "conduit.host/whisper-clip-speech-recognize@1";

pub fn whisper_speech_offer() -> CapabilityOffer {
    offer(
        conduit_tongues::speech_recognition_contract(),
        Identity {
            capability: "speech-recognize-whisper-s16le-16000-mono",
            profile: WHISPER_SPEECH_PROFILE,
            implementation: WHISPER_SPEECH_IMPLEMENTATION,
            artifact: WHISPER_SPEECH_ARTIFACT,
        },
        HostCallRequirement {
            contract_id: HostCallContractId::from(WHISPER_SPEECH_OPERATION),
            target_kind: Some(kind_id(conduit_tongues::SPEECH_RECOGNITION_RESULT_KIND)),
            maximum_in_flight: 1,
            maximum_input_bytes: conduit_tongues::MAXIMUM_RECOGNITION_AUDIO_BYTES as u32,
            maximum_output_bytes: conduit_tongues::MAXIMUM_RECOGNITION_RESULT_BYTES as u32,
        },
        vec![resource_requirement(WHISPER_PROCESS_RESOURCE_CLASS, 1)],
    )
}

pub fn whisper_clip_speech_offer() -> CapabilityOffer {
    offer(
        conduit_tongues::speech_clip_recognition_contract(),
        Identity {
            capability: "speech-recognize-clip-whisper-s16le-16000-mono",
            profile: WHISPER_CLIP_SPEECH_PROFILE,
            implementation: WHISPER_CLIP_SPEECH_IMPLEMENTATION,
            artifact: WHISPER_CLIP_SPEECH_ARTIFACT,
        },
        HostCallRequirement {
            contract_id: HostCallContractId::from(WHISPER_CLIP_SPEECH_OPERATION),
            target_kind: Some(kind_id(conduit_tongues::SPEECH_RECOGNITION_RESULT_KIND)),
            maximum_in_flight: 1,
            maximum_input_bytes: conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32,
            maximum_output_bytes: conduit_tongues::MAXIMUM_RECOGNITION_RESULT_BYTES as u32,
        },
        vec![resource_requirement(WHISPER_PROCESS_RESOURCE_CLASS, 1)],
    )
}

pub const WHISPER_WINDOWS_IMPLEMENTATION: &str = "std/whisper-recognition-windows@1";
pub const WHISPER_WINDOWS_OPERATION: &str = "conduit.host/whisper-recognition-window@1";

pub fn whisper_windows_offer() -> CapabilityOffer {
    whisper_windows_offer_ref().clone()
}

pub fn whisper_windows_offer_ref() -> &'static CapabilityOffer {
    static OFFER: std::sync::OnceLock<CapabilityOffer> = std::sync::OnceLock::new();
    OFFER.get_or_init(|| {
        offer(
            conduit_tongues::speech_window_flow_recognition_contract(),
            Identity {
                capability: "speech-recognize-windows-whisper-s16le-16000-mono",
                profile: "std/whisper-recognition-windows-hosted@1",
                implementation: WHISPER_WINDOWS_IMPLEMENTATION,
                artifact: "conduit-std-host/whisper-recognition-windows@1",
            },
            HostCallRequirement {
                contract_id: HostCallContractId::from(WHISPER_WINDOWS_OPERATION),
                target_kind: Some(kind_id(conduit_tongues::RECOGNITION_EVENT_VALUE_KIND)),
                maximum_in_flight: 1,
                maximum_input_bytes: conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32,
                maximum_output_bytes: conduit_tongues::MAXIMUM_RECOGNITION_EVENT_BYTES as u32,
            },
            vec![resource_requirement(WHISPER_PROCESS_RESOURCE_CLASS, 1)],
        )
    })
}

pub const WHISPER_COMMITTED_CLIPS_IMPLEMENTATION: &str = "std/whisper-committed-clips@1";
pub const WHISPER_COMMITTED_CLIPS_OPERATION: &str = "conduit.host/whisper-committed-clip@1";

pub fn whisper_committed_clips_offer() -> CapabilityOffer {
    whisper_committed_clips_offer_ref().clone()
}

pub fn whisper_committed_clips_offer_ref() -> &'static CapabilityOffer {
    static OFFER: std::sync::OnceLock<CapabilityOffer> = std::sync::OnceLock::new();
    OFFER.get_or_init(|| {
        let contract = conduit_tongues::speech_recognize_committed_clips_contract();
        let output = contract.outputs[0].value_kind.clone();
        offer(
            contract,
            Identity {
                capability: "speech-recognize-committed-clips-whisper-s16le-16000-mono",
                profile: "std/whisper-committed-clips-hosted@1",
                implementation: WHISPER_COMMITTED_CLIPS_IMPLEMENTATION,
                artifact: "conduit-std-host/whisper-committed-clips@1",
            },
            HostCallRequirement {
                contract_id: HostCallContractId::from(WHISPER_COMMITTED_CLIPS_OPERATION),
                target_kind: Some(output),
                maximum_in_flight: 1,
                maximum_input_bytes: conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32,
                maximum_output_bytes: conduit_tongues::MAXIMUM_COMMITTED_CLIP_TURN_BYTES,
            },
            vec![resource_requirement(WHISPER_PROCESS_RESOURCE_CLASS, 1)],
        )
    })
}

pub const RECOGNITION_TO_TEXT_STD_PROFILE: &str = "std/recognition-to-text-hosted@1";
pub const RECOGNITION_TO_TEXT_STD_IMPLEMENTATION: &str = "std/recognition-to-text@1";
pub const RECOGNITION_TO_TEXT_STD_ARTIFACT: &str = "conduit-std-host/recognition-to-text@1";
pub const RECOGNITION_TO_TEXT_OPERATION: &str = "conduit.host/recognition-to-text@1";
pub const COMMITTED_TURN_TO_TEXT_OPERATION: &str = "conduit.host/committed-turn-to-text@1";

pub fn recognition_to_text_std_offer() -> CapabilityOffer {
    offer(
        conduit_tongues::speech_recognition_to_text_contract(),
        Identity {
            capability: "std-recognition-to-text-v1",
            profile: RECOGNITION_TO_TEXT_STD_PROFILE,
            implementation: RECOGNITION_TO_TEXT_STD_IMPLEMENTATION,
            artifact: RECOGNITION_TO_TEXT_STD_ARTIFACT,
        },
        HostCallRequirement {
            contract_id: HostCallContractId::from(RECOGNITION_TO_TEXT_OPERATION),
            target_kind: Some(kind_id(conduit_tongues::SPEECH_RECOGNITION_TO_TEXT_KIND)),
            maximum_in_flight: 1,
            maximum_input_bytes: conduit_tongues::MAXIMUM_RECOGNITION_RESULT_BYTES as u32,
            maximum_output_bytes: conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES as u32,
        },
        Vec::new(),
    )
}

pub fn committed_turn_to_text_std_offer() -> CapabilityOffer {
    offer(
        conduit_tongues::committed_turn_to_text_contract(),
        Identity {
            capability: "std-committed-turn-to-text-v1",
            profile: RECOGNITION_TO_TEXT_STD_PROFILE,
            implementation: RECOGNITION_TO_TEXT_STD_IMPLEMENTATION,
            artifact: RECOGNITION_TO_TEXT_STD_ARTIFACT,
        },
        HostCallRequirement {
            contract_id: HostCallContractId::from(COMMITTED_TURN_TO_TEXT_OPERATION),
            target_kind: Some(kind_id(conduit_tongues::COMMITTED_TURN_TO_TEXT_KIND)),
            maximum_in_flight: 1,
            maximum_input_bytes: conduit_tongues::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES as u32,
            maximum_output_bytes: conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES as u32,
        },
        Vec::new(),
    )
}

pub const ADDRESSED_TURN_TO_TEXT_IMPLEMENTATION: &str = "std/addressed-turn-to-text@1";
pub const ADDRESSED_TURN_TO_TEXT_ARTIFACT: &str = "conduit-std-host/addressed-turn-to-text@1";

pub fn addressed_turn_to_text_std_offer() -> CapabilityOffer {
    addressed_turn_to_text_std_offer_ref().clone()
}

pub fn addressed_turn_to_text_std_offer_ref() -> &'static CapabilityOffer {
    static OFFER: std::sync::OnceLock<CapabilityOffer> = std::sync::OnceLock::new();
    OFFER.get_or_init(|| {
        use conduit_core::{Back, BackOfferBuilder};
        BackOfferBuilder::new(
            conduit_tongues::addressed_turn_to_text_semantic_contract(),
            Back {
                capability_id: "std-addressed-turn-to-text-v1".into(),
                execution_profile_id: RECOGNITION_TO_TEXT_STD_PROFILE.into(),
                implementation_id: ADDRESSED_TURN_TO_TEXT_IMPLEMENTATION.into(),
                artifact_id: ADDRESSED_TURN_TO_TEXT_ARTIFACT.into(),
                host_calls: Vec::new(),
                resource_requirements: Vec::new(),
                authority_requirements: Vec::new(),
            },
        )
        .build()
    })
}

pub const ADDRESSED_CLIP_TO_TEXT_IMPLEMENTATION: &str = "std/addressed-clip-to-text@1";
pub const ADDRESSED_CLIP_TO_TEXT_ARTIFACT: &str = "conduit-std-host/addressed-clip-to-text@1";

pub fn addressed_clip_to_text_std_offer_ref() -> &'static CapabilityOffer {
    static OFFER: std::sync::OnceLock<CapabilityOffer> = std::sync::OnceLock::new();
    OFFER.get_or_init(|| {
        use conduit_core::{Back, BackOfferBuilder};
        BackOfferBuilder::new(
            conduit_tongues::addressed_clip_to_text_semantic_contract(),
            Back {
                capability_id: "std-addressed-clip-to-text-v1".into(),
                execution_profile_id: RECOGNITION_TO_TEXT_STD_PROFILE.into(),
                implementation_id: ADDRESSED_CLIP_TO_TEXT_IMPLEMENTATION.into(),
                artifact_id: ADDRESSED_CLIP_TO_TEXT_ARTIFACT.into(),
                host_calls: Vec::new(),
                resource_requirements: Vec::new(),
                authority_requirements: Vec::new(),
            },
        )
        .build()
    })
}

#[derive(Clone, Copy)]
struct Identity<'a> {
    capability: &'a str,
    profile: &'a str,
    implementation: &'a str,
    artifact: &'a str,
}

fn offer(
    contract: conduit_tongues::SpeechRecognitionContract,
    identity: Identity<'_>,
    host_call: HostCallRequirement,
    resources: Vec<ResourceRequirement>,
) -> CapabilityOffer {
    BackOfferBuilder::new(
        contract.into_semantic_capability_contract(),
        Back {
            capability_id: CapabilityId::from(identity.capability),
            execution_profile_id: ExecutionProfileId::from(identity.profile),
            implementation_id: ImplementationId::from(identity.implementation),
            artifact_id: ArtifactId::from(identity.artifact),
            host_calls: vec![host_call],
            resource_requirements: resources,
            authority_requirements: Vec::new(),
        },
    )
    .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offer_preserves_the_portable_front_and_finite_bounds() {
        let offer = recognition_to_text_std_offer();
        let contract = conduit_tongues::speech_recognition_to_text_contract();
        assert_eq!(offer.kind_id, contract.kind_id);
        assert_eq!(offer.inputs, contract.inputs);
        assert_eq!(offer.outputs, contract.outputs);
        assert_eq!(offer.limits, contract.limits);
        assert_eq!(offer.host_calls.len(), 1);
    }

    #[test]
    fn committed_turn_offer_preserves_the_flow_front_and_finite_bounds() {
        let offer = committed_turn_to_text_std_offer();
        let contract = conduit_tongues::committed_turn_to_text_contract();
        assert_eq!(offer.kind_id, contract.kind_id);
        assert_eq!(offer.inputs, contract.inputs);
        assert_eq!(offer.outputs, contract.outputs);
        assert_eq!(offer.limits, contract.limits);
        assert_eq!(offer.host_calls.len(), 1);
    }

    #[test]
    fn whisper_offer_preserves_portable_recognition_and_process_bounds() {
        let offer = whisper_speech_offer();
        let contract = conduit_tongues::speech_recognition_contract();
        assert_eq!(offer.kind_id, contract.kind_id);
        assert_eq!(offer.inputs, contract.inputs);
        assert_eq!(offer.outputs, contract.outputs);
        assert_eq!(offer.limits, contract.limits);
        assert_eq!(offer.resource_requirements.len(), 1);
        assert_eq!(offer.host_calls[0].maximum_in_flight, 1);
    }

    #[test]
    fn whisper_clip_offer_preserves_the_distinct_bounded_clip_contract() {
        let offer = whisper_clip_speech_offer();
        let contract = conduit_tongues::speech_clip_recognition_contract();
        assert_eq!(offer.kind_id, contract.kind_id);
        assert_eq!(offer.inputs, contract.inputs);
        assert_eq!(offer.outputs, contract.outputs);
        assert_eq!(offer.limits, contract.limits);
        assert_eq!(offer.resource_requirements.len(), 1);
        assert_eq!(
            offer.host_calls[0].maximum_input_bytes,
            conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32
        );
    }

    #[test]
    fn committed_clip_whisper_offer_has_a_distinct_operation_and_bounded_payload() {
        let offer = whisper_committed_clips_offer();
        let contract = conduit_tongues::speech_recognize_committed_clips_contract();
        let call = &offer.host_calls[0];
        assert_eq!(offer.outputs, contract.outputs);
        assert_eq!(
            call.target_kind.as_ref(),
            Some(&offer.outputs[0].value_kind)
        );
        assert_eq!(
            call.maximum_output_bytes,
            conduit_tongues::MAXIMUM_COMMITTED_CLIP_TURN_BYTES
        );
        let prior = whisper_windows_offer();
        assert_ne!(
            offer.implementation.implementation_id,
            prior.implementation.implementation_id
        );
        assert_ne!(call.contract_id, prior.host_calls[0].contract_id);
        assert_eq!(offer.resource_requirements, prior.resource_requirements);
    }
}
