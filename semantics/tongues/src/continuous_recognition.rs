//! Typed stream adapters for successive utterances.

use conduit_core::{kind_id, CapabilityLimits, Kind, KindIdentity, PortDirection, PortTemporal};
use conduit_plot::KindProjection;

use super::recognition_adapters::{port, semantic_contract};

pub const SPEECH_ENDPOINT_TO_CLIPS_KIND: &str = "speech/endpoint-to-clips";
pub const SPEECH_ENDPOINT_TO_CLIPS_REVISION: &str = "conduit.speech/endpoint-to-clips@1";
pub const SPEECH_RESULTS_TO_EVENTS_KIND: &str = "speech/results-to-events";
pub const SPEECH_RESULTS_TO_EVENTS_REVISION: &str = "conduit.speech/results-to-events@1";

/// Endpoint normalized PCM into successive finite utterances. Closing the
/// input closes the clip flow; it is not the delimiter for an utterance.
pub fn speech_endpoint_to_clips_semantic_contract() -> Kind {
    let definition = KindProjection {
        kind_id: kind_id(SPEECH_ENDPOINT_TO_CLIPS_KIND),
        kind_contract_revision: KindIdentity::from(SPEECH_ENDPOINT_TO_CLIPS_REVISION),
        inputs: vec![port(
            "frames",
            conduit_audio::AUDIO_PCM_INFO_ID,
            PortDirection::Input,
            PortTemporal::Flow { closes: true },
        )],
        outputs: vec![port(
            "clips",
            conduit_audio::AUDIO_PCM_CLIP_INFO_ID,
            PortDirection::Output,
            PortTemporal::Flow { closes: true },
        )],
        configuration: Default::default(),
    };
    semantic_contract(
        definition,
        CapabilityLimits {
            max_active_instances: 1,
            max_queue_items: 1,
            max_queue_bytes: conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32,
        },
    )
}

/// Map each clip result to its canonical event. A no-speech clip emits no
/// user message. Only upstream Flow closure closes the events output.
pub fn speech_results_to_events_semantic_contract() -> Kind {
    let mut definition = crate::speech_result_to_event_stream_definition();
    definition.kind_id = kind_id(SPEECH_RESULTS_TO_EVENTS_KIND);
    definition.kind_contract_revision = KindIdentity::from(SPEECH_RESULTS_TO_EVENTS_REVISION);
    definition.inputs[0].temporal = PortTemporal::Flow { closes: true };
    semantic_contract(definition, crate::speech_result_to_event_stream_limits())
}

/// Each complete clip is an independent recognition request in the same Flow.
pub const SPEECH_RECOGNIZE_CLIPS_KIND: &str = "speech/recognize-clips";
pub const SPEECH_RECOGNIZE_CLIPS_REVISION: &str = "conduit.speech/recognize-clips@1";

pub fn speech_recognize_clips_contract() -> crate::SpeechRecognitionContract {
    let mut contract = crate::speech_clip_recognition_contract();
    contract.kind_id = kind_id(SPEECH_RECOGNIZE_CLIPS_KIND);
    contract.kind_contract_revision = KindIdentity::from(SPEECH_RECOGNIZE_CLIPS_REVISION);
    contract.inputs[0].temporal = PortTemporal::Flow { closes: true };
    contract.outputs[0].temporal = PortTemporal::Flow { closes: true };
    contract
}
