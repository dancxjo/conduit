//! Hosted std realizations for explicit Tongues single-shot/streaming adapters.

use conduit_core::{
    kind_id, ArtifactId, Back, BackOfferBuilder, CapabilityId, CapabilityOffer, ExecutionProfileId,
    HostCallContractId, HostCallRequirement, ImplementationId, Kind,
};

pub const SPEECH_WINDOW_TO_CLIP_STD_IMPLEMENTATION: &str = "std/speech-window-to-clip@1";
pub const SPEECH_RESULT_TO_EVENT_STREAM_STD_IMPLEMENTATION: &str =
    "std/speech-result-to-event-stream@1";

pub const SPEECH_WINDOW_PUSH_OPERATION: &str = "conduit.host/speech-window-push@1";
pub const SPEECH_WINDOW_CLOSE_OPERATION: &str = "conduit.host/speech-window-close@1";
pub const SPEECH_RESULT_TO_EVENT_OPERATION: &str = "conduit.host/speech-result-to-event-stream@1";

pub fn speech_window_to_clip_std_offer() -> CapabilityOffer {
    offer(
        conduit_tongues::speech_window_to_clip_semantic_contract(),
        "std-speech-window-to-clip-v1",
        "std/speech-window-kernel@1",
        SPEECH_WINDOW_TO_CLIP_STD_IMPLEMENTATION,
        "conduit-std-host/speech-window-to-clip@1",
        vec![
            HostCallRequirement {
                contract_id: HostCallContractId::from(SPEECH_WINDOW_CLOSE_OPERATION),
                target_kind: Some(kind_id(conduit_tongues::SPEECH_WINDOW_TO_CLIP_KIND)),
                maximum_in_flight: 1,
                maximum_input_bytes: 1,
                maximum_output_bytes: conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32,
            },
            HostCallRequirement {
                contract_id: HostCallContractId::from(SPEECH_WINDOW_PUSH_OPERATION),
                target_kind: Some(kind_id(conduit_audio::AUDIO_PCM_INFO_ID)),
                maximum_in_flight: 1,
                maximum_input_bytes: conduit_audio::MAXIMUM_PCM_FRAME_BYTES
                    + conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN as u32,
                maximum_output_bytes: 0,
            },
        ],
    )
}

pub fn speech_result_to_event_stream_std_offer() -> CapabilityOffer {
    offer(
        conduit_tongues::speech_result_to_event_stream_semantic_contract(),
        "std-speech-result-to-event-stream-v1",
        "std/speech-result-event-kernel@1",
        SPEECH_RESULT_TO_EVENT_STREAM_STD_IMPLEMENTATION,
        "conduit-std-host/speech-result-to-event-stream@1",
        vec![HostCallRequirement {
            contract_id: HostCallContractId::from(SPEECH_RESULT_TO_EVENT_OPERATION),
            target_kind: Some(kind_id(conduit_tongues::SPEECH_RESULT_TO_EVENT_STREAM_KIND)),
            maximum_in_flight: 1,
            maximum_input_bytes: conduit_tongues::MAXIMUM_RECOGNITION_RESULT_BYTES as u32,
            maximum_output_bytes: conduit_tongues::MAXIMUM_RECOGNITION_EVENT_BYTES as u32,
        }],
    )
}

pub const SPEECH_ENDPOINT_STD_IMPLEMENTATION: &str = "std/speech-endpoint@1";
pub const SPEECH_ENDPOINT_OPERATION: &str = "conduit.host/speech-endpoint@1";
pub const SPEECH_ENDPOINT_MAXIMUM_CLIP_BYTES: u32 = conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32;

pub fn speech_endpoint_std_offer() -> CapabilityOffer {
    offer(
        conduit_tongues::speech_endpoint_to_clips_semantic_contract(),
        "std-speech-endpoint-v1",
        "std/speech-endpoint-kernel@1",
        SPEECH_ENDPOINT_STD_IMPLEMENTATION,
        "conduit-std-host/speech-endpoint@1",
        vec![HostCallRequirement {
            contract_id: HostCallContractId::from(SPEECH_ENDPOINT_OPERATION),
            target_kind: Some(kind_id(conduit_audio::AUDIO_PCM_INFO_ID)),
            maximum_in_flight: 1,
            maximum_input_bytes: conduit_audio::MAXIMUM_PCM_FRAME_BYTES
                + conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN as u32,
            maximum_output_bytes: SPEECH_ENDPOINT_MAXIMUM_CLIP_BYTES,
        }],
    )
}

pub const SPEECH_RESULTS_TO_EVENTS_STD_IMPLEMENTATION: &str = "std/speech-results-to-events@1";

pub fn speech_results_to_events_std_offer() -> CapabilityOffer {
    offer(
        conduit_tongues::speech_results_to_events_semantic_contract(),
        "std-speech-results-to-events-v1",
        "std/speech-results-events-kernel@1",
        SPEECH_RESULTS_TO_EVENTS_STD_IMPLEMENTATION,
        "conduit-std-host/speech-results-to-events@1",
        speech_result_to_event_stream_std_offer().host_calls,
    )
}

fn offer(
    contract: Kind,
    capability: &str,
    profile: &str,
    implementation: &str,
    artifact: &str,
    host_calls: Vec<HostCallRequirement>,
) -> CapabilityOffer {
    BackOfferBuilder::new(
        contract,
        Back {
            capability_id: CapabilityId::from(capability),
            execution_profile_id: ExecutionProfileId::from(profile),
            implementation_id: ImplementationId::from(implementation),
            artifact_id: ArtifactId::from(artifact),
            host_calls,
            resource_requirements: Vec::new(),
            authority_requirements: Vec::new(),
        },
    )
    .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_preserve_explicit_tongues_adapter_fronts() {
        let window = speech_window_to_clip_std_offer();
        let window_definition = conduit_tongues::speech_window_to_clip_definition();
        assert_eq!(window.kind_id, window_definition.kind_id);
        assert_eq!(window.inputs, window_definition.inputs);
        assert_eq!(window.outputs, window_definition.outputs);
        assert_eq!(window.host_calls.len(), 2);
        assert_eq!(
            window.host_calls[0].contract_id.as_str(),
            SPEECH_WINDOW_CLOSE_OPERATION
        );
        assert_eq!(
            window.host_calls[1].contract_id.as_str(),
            SPEECH_WINDOW_PUSH_OPERATION
        );

        let stream = speech_result_to_event_stream_std_offer();
        let stream_definition = conduit_tongues::speech_result_to_event_stream_definition();
        assert_eq!(stream.kind_id, stream_definition.kind_id);
        assert_eq!(stream.inputs, stream_definition.inputs);
        assert_eq!(stream.outputs, stream_definition.outputs);
        assert_eq!(stream.host_calls.len(), 1);
    }
}
