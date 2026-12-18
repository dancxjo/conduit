//! Explicit adapters between bounded single-shot speech and streaming speech.
//!
//! These Gears make temporal conversion visible in the expanded Plot and Plan.
//! Provider mechanics such as Whisper process invocation and PCM resampling remain
//! realization truth below these portable fronts.

use conduit_core::{
    kind_id, port_id, CapabilityLimits, Kind, KindIdentity, PortDescriptor, PortDirection,
    PortTemporal,
};
use conduit_plot::{
    check_syntax_document, parse_syntax_document, CanonicalBackCatalog, KindProjection,
    KindSignature, ProfileCatalog, StartupCatalog,
};
use sha2::{Digest, Sha256};
use std::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};

use crate::{
    decode_speech_recognition_result, encode_recognition_event, RecognitionEvent,
    MAXIMUM_RECOGNITION_EVENT_BYTES, MAXIMUM_RECOGNITION_RESULT_BYTES,
    MAXIMUM_STREAMING_AUDIO_BYTES, STREAMING_SPEECH_RECOGNIZE_KIND,
};
use speaking::{SegmentId, TextRole};

pub const SPEECH_ENDPOINT_TO_CLIPS_KIND: &str = "speech/endpoint-to-clips";
pub const SPEECH_ENDPOINT_TO_CLIPS_REVISION: &str = "conduit.speech/endpoint-to-clips@1";
pub const SPEECH_WINDOW_TO_CLIP_KIND: &str = "speech/window-to-clip";
pub const SPEECH_WINDOW_TO_CLIP_REVISION: &str = "conduit.speech/window-to-clip@1";
pub const SPEECH_RESULT_TO_EVENT_STREAM_KIND: &str = "speech/result-to-event-stream";
pub const SPEECH_RESULT_TO_EVENT_STREAM_REVISION: &str = "conduit.speech/result-to-event-stream@1";
pub const SPEECH_RESULTS_TO_EVENTS_KIND: &str = "speech/results-to-events";
pub const SPEECH_RESULTS_TO_EVENTS_REVISION: &str = "conduit.speech/results-to-events@1";
const STREAMING_RECOGNITION_BACK: &str = r#"plot speech/recognize-stream (
    language-request: LanguageRequest
    audio: audio/pcm-frames@1...| >> events: speech/recognition-event@1...|
) {
    window: speech/window-to-clip
    recognize: speech/recognize-clip(language-request)
    stream: speech/result-to-event-stream

    audio >> window.frames
    window.clip >> recognize.clip
    recognize.result >> stream.result
    stream.events >> events
}
"#;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecognitionAdapterRefusal {
    InvalidResult,
    Encoding,
}

/// Maximum source blocks retained by the clip-only recognition adapter.
///
/// This is finite realization state for adapting a streaming Front to a
/// single-shot provider, not part of Tongues' recognition event semantics.
pub const MAXIMUM_ACOUSTIC_WINDOW_ITEMS: usize = 8_192;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AcousticWindowRefusal {
    BoundExceeded,
    Closed,
}

/// Bounded PCM retention for the explicit streaming-to-single-shot adapter.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AcousticWindow {
    bytes: Vec<u8>,
    maximum_bytes: usize,
    items: usize,
    closed: bool,
}

impl AcousticWindow {
    pub fn new(maximum_bytes: usize) -> Result<Self, AcousticWindowRefusal> {
        if maximum_bytes == 0 || maximum_bytes > MAXIMUM_STREAMING_AUDIO_BYTES {
            return Err(AcousticWindowRefusal::BoundExceeded);
        }
        Ok(Self {
            bytes: Vec::with_capacity(maximum_bytes),
            maximum_bytes,
            items: 0,
            closed: false,
        })
    }

    pub fn push(&mut self, pcm: &[u8]) -> Result<(), AcousticWindowRefusal> {
        if self.closed {
            return Err(AcousticWindowRefusal::Closed);
        }
        if self.items >= MAXIMUM_ACOUSTIC_WINDOW_ITEMS {
            return Err(AcousticWindowRefusal::BoundExceeded);
        }
        let length = self
            .bytes
            .len()
            .checked_add(pcm.len())
            .filter(|length| *length <= self.maximum_bytes)
            .ok_or(AcousticWindowRefusal::BoundExceeded)?;
        self.bytes.extend_from_slice(pcm);
        self.items += 1;
        debug_assert_eq!(self.bytes.len(), length);
        Ok(())
    }

    pub fn window(&self) -> &[u8] {
        &self.bytes
    }

    /// Releases one completed provider window while retaining its allocation.
    pub fn release(&mut self) {
        self.bytes.clear();
        self.items = 0;
    }

    pub fn cancel(&mut self) {
        self.bytes.clear();
        self.items = 0;
        self.closed = true;
    }

    pub fn provider_lost(&mut self) {
        self.cancel();
    }

    pub fn retained_bytes(&self) -> usize {
        self.bytes.len()
    }

    pub const fn retained_items(&self) -> usize {
        self.items
    }
}

pub fn speech_window_to_clip_definition() -> KindProjection {
    KindProjection {
        kind_id: kind_id(SPEECH_WINDOW_TO_CLIP_KIND),
        kind_contract_revision: KindIdentity::from(SPEECH_WINDOW_TO_CLIP_REVISION),
        inputs: vec![port(
            "frames",
            conduit_audio::AUDIO_PCM_INFO_ID,
            PortDirection::Input,
            PortTemporal::Flow { closes: true },
        )],
        outputs: vec![port(
            "clip",
            conduit_audio::AUDIO_PCM_CLIP_INFO_ID,
            PortDirection::Output,
            PortTemporal::Value,
        )],
        configuration: Default::default(),
    }
}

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

pub fn speech_result_to_event_stream_definition() -> KindProjection {
    KindProjection {
        kind_id: kind_id(SPEECH_RESULT_TO_EVENT_STREAM_KIND),
        kind_contract_revision: KindIdentity::from(SPEECH_RESULT_TO_EVENT_STREAM_REVISION),
        inputs: vec![port(
            "result",
            crate::SPEECH_RECOGNITION_RESULT_KIND,
            PortDirection::Input,
            PortTemporal::Value,
        )],
        outputs: vec![port(
            "events",
            crate::RECOGNITION_EVENT_VALUE_KIND,
            PortDirection::Output,
            PortTemporal::Flow { closes: true },
        )],
        configuration: Default::default(),
    }
}

pub fn speech_window_to_clip_limits() -> CapabilityLimits {
    CapabilityLimits {
        max_active_instances: 1,
        max_queue_items: crate::MAXIMUM_STREAMING_AUDIO_ITEMS,
        max_queue_bytes: MAXIMUM_STREAMING_AUDIO_BYTES as u32,
    }
}

pub fn speech_result_to_event_stream_limits() -> CapabilityLimits {
    CapabilityLimits {
        max_active_instances: 1,
        max_queue_items: 1,
        max_queue_bytes: MAXIMUM_RECOGNITION_RESULT_BYTES.max(MAXIMUM_RECOGNITION_EVENT_BYTES)
            as u32,
    }
}

pub fn speech_window_to_clip_semantic_contract() -> Kind {
    semantic_contract(
        speech_window_to_clip_definition(),
        speech_window_to_clip_limits(),
    )
}

pub fn speech_result_to_event_stream_semantic_contract() -> Kind {
    semantic_contract(
        speech_result_to_event_stream_definition(),
        speech_result_to_event_stream_limits(),
    )
}

pub fn speech_results_to_events_semantic_contract() -> Kind {
    let mut definition = speech_result_to_event_stream_definition();
    definition.kind_id = kind_id(SPEECH_RESULTS_TO_EVENTS_KIND);
    definition.kind_contract_revision = KindIdentity::from(SPEECH_RESULTS_TO_EVENTS_REVISION);
    definition.inputs[0].temporal = PortTemporal::Flow { closes: true };
    semantic_contract(definition, speech_result_to_event_stream_limits())
}

fn semantic_contract(definition: KindProjection, limits: CapabilityLimits) -> Kind {
    Kind {
        startup_parameters: Vec::new(),
        shorthand: None,
        kind_id: definition.kind_id,
        kind_contract_revision: definition.kind_contract_revision,
        inputs: definition.inputs,
        outputs: definition.outputs,
        configuration: Default::default(),
        semantic_laws: Default::default(),
        limits,
    }
}

pub fn install_speech_recognition_adapters(
    startup: &mut StartupCatalog,
    profile: &mut ProfileCatalog,
) -> Result<(), String> {
    for kind in [
        speech_endpoint_to_clips_semantic_contract(),
        speech_window_to_clip_semantic_contract(),
        speech_result_to_event_stream_semantic_contract(),
        speech_results_to_events_semantic_contract(),
    ] {
        startup.insert(KindSignature {
            kind: kind.kind_id.as_str().to_string(),
            startup_parameters: Vec::new(),
        })?;
        profile
            .insert_kind(kind)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// Reviewed realization Back for a single-shot recognizer serving the portable
/// streaming recognition Front. The Back is semantic and provider-neutral.
pub fn install_single_shot_streaming_recognition_back(
    startup: &StartupCatalog,
    profile: &ProfileCatalog,
    backs: &mut CanonicalBackCatalog,
) -> Result<(), String> {
    let checked =
        check_syntax_document(&parse_syntax_document(STREAMING_RECOGNITION_BACK), startup)
            .map_err(|error| format!("check streaming-recognition Back: {error:?}"))?;
    let definition = profile
        .canonical_kind(&kind_id(STREAMING_SPEECH_RECOGNIZE_KIND))
        .ok_or_else(|| "missing streaming speech recognition definition".to_string())?;
    backs
        .insert(definition, &checked, STREAMING_SPEECH_RECOGNIZE_KIND)
        .map_err(|error| format!("install streaming-recognition Back: {error:?}"))
}

/// Convert one exact single-shot result into one Tongues event and a closing
/// Flow. Recognized text becomes one immutable recognition commit; no-speech
/// closes normally without manufacturing a user turn.
pub fn recognition_result_to_terminal_event(
    encoded_result: &[u8],
) -> Result<Vec<u8>, RecognitionAdapterRefusal> {
    let event = recognition_result_event(encoded_result)?.unwrap_or(RecognitionEvent::Completed);
    encode_recognition_event(&event).map_err(|_| RecognitionAdapterRefusal::Encoding)
}

/// Project one result in an open recognition Flow. Silence has no event and
/// does not signal completion of the enclosing Flow.
pub fn recognition_result_to_flow_event(
    encoded_result: &[u8],
) -> Result<Option<Vec<u8>>, RecognitionAdapterRefusal> {
    recognition_result_event(encoded_result)?
        .map(|event| {
            encode_recognition_event(&event).map_err(|_| RecognitionAdapterRefusal::Encoding)
        })
        .transpose()
}

fn recognition_result_event(
    encoded_result: &[u8],
) -> Result<Option<RecognitionEvent>, RecognitionAdapterRefusal> {
    let result = decode_speech_recognition_result(encoded_result)
        .map_err(|_| RecognitionAdapterRefusal::InvalidResult)?;
    let event = match result {
        crate::SpeechRecognitionResult::Recognized(result) => {
            let text = result.text().get().clone();
            let mut identity = Sha256::new();
            identity.update(b"conduit-single-shot-recognition-segment-v1\0");
            identity.update(result.audio_sha256().get());
            identity.update(result.provider_identity().get().as_bytes());
            RecognitionEvent::CommittedSegment {
                role: TextRole::Recognition,
                segment_id: SegmentId(format!("recognition/single-shot/{:x}", identity.finalize())),
                text,
                words: Vec::new(),
                language: None,
                speaker_id: None,
                confidence: None,
            }
        }
        crate::SpeechRecognitionResult::NoSpeech(_) => return Ok(None),
    };
    Ok(Some(event))
}

fn port(
    name: &str,
    value_kind: &str,
    direction: PortDirection,
    temporal: PortTemporal,
) -> PortDescriptor {
    PortDescriptor {
        port_id: port_id(name),
        value_kind: kind_id(value_kind),
        direction,
        temporal,
        abnormal_kind: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encode_speech_recognition_result;

    #[test]
    fn explicit_adapters_preserve_temporal_direction() {
        let window = speech_window_to_clip_definition();
        assert_eq!(
            window.inputs[0].temporal,
            PortTemporal::Flow { closes: true }
        );
        assert_eq!(window.outputs[0].temporal, PortTemporal::Value);

        let stream = speech_result_to_event_stream_definition();
        assert_eq!(stream.inputs[0].temporal, PortTemporal::Value);
        assert_eq!(
            stream.outputs[0].temporal,
            PortTemporal::Flow { closes: true }
        );
    }

    #[test]
    fn single_shot_result_becomes_one_tongues_recognition_commit() {
        let encoded = encode_speech_recognition_result(
            &crate::recognized_result(
                [7; 32],
                320,
                "fixture/provider@1".into(),
                "Hello Margret".into(),
            )
            .unwrap(),
        )
        .unwrap();
        let event = crate::decode_recognition_event(
            &recognition_result_to_terminal_event(&encoded).unwrap(),
        )
        .unwrap();
        match &event {
            speaking::StreamEvent::CommittedSegment {
                role,
                segment_id,
                text,
                ..
            } => {
                assert_eq!(role, &TextRole::Recognition);
                assert!(segment_id.0.starts_with("recognition/single-shot/"));
                assert_eq!(text, "Hello Margret");
            }
            other => panic!("expected committed recognition segment, got {other:?}"),
        }
        let message = crate::committed_user_message(&event)
            .unwrap()
            .expect("recognition commit crosses the body turn boundary");
        assert_eq!(message.text, "Hello Margret");
    }

    #[test]
    fn single_shot_no_speech_completes_without_a_user_turn() {
        let encoded = encode_speech_recognition_result(
            &crate::no_speech_result([0; 32], 320, "fixture/provider@1".into()).unwrap(),
        )
        .unwrap();
        let event = crate::decode_recognition_event(
            &recognition_result_to_terminal_event(&encoded).unwrap(),
        )
        .unwrap();
        assert_eq!(event, speaking::StreamEvent::Completed);
        assert!(recognition_result_to_flow_event(&encoded)
            .unwrap()
            .is_none());
        assert!(crate::committed_user_message(&event).unwrap().is_none());
    }

    #[test]
    fn acoustic_window_is_bounded_reusable_and_cancellable() {
        let mut window = AcousticWindow::new(4).unwrap();
        window.push(&[1, 2]).unwrap();
        assert_eq!(window.retained_bytes(), 2);
        assert_eq!(window.retained_items(), 1);
        assert_eq!(
            window.push(&[3, 4, 5]),
            Err(AcousticWindowRefusal::BoundExceeded)
        );
        window.release();
        assert_eq!(window.retained_bytes(), 0);
        assert_eq!(window.retained_items(), 0);
        window.push(&[3, 4]).unwrap();
        window.cancel();
        assert_eq!(window.retained_bytes(), 0);
        assert_eq!(window.push(&[5]), Err(AcousticWindowRefusal::Closed));
    }

    #[test]
    fn streaming_back_preserves_the_exact_checked_front_including_shorthand() {
        let mut startup = StartupCatalog::new();
        let mut profile = ProfileCatalog::new();
        crate::install_speech_recognition_catalog(&mut startup, &mut profile).unwrap();
        let checked =
            check_syntax_document(&parse_syntax_document(STREAMING_RECOGNITION_BACK), &startup)
                .unwrap();
        let plot = checked
            .plots
            .iter()
            .find(|plot| plot.name == STREAMING_SPEECH_RECOGNIZE_KIND)
            .unwrap();
        let definition = profile
            .get(&kind_id(STREAMING_SPEECH_RECOGNIZE_KIND))
            .unwrap();
        let expected = conduit_core::CheckedFront::new(
            vec![conduit_language::language_request_parameter()],
            definition.inputs.clone(),
            definition.outputs.clone(),
            Some((
                definition.inputs[0].port_id.clone(),
                definition.outputs[0].port_id.clone(),
            )),
        );
        assert_eq!(plot.checked_front(), expected);
    }

    #[test]
    fn successive_utterances_expand_as_an_ordinary_clip_flow() {
        let mut startup = StartupCatalog::new();
        let mut profile = ProfileCatalog::new();
        crate::install_speech_recognition_catalog(&mut startup, &mut profile).unwrap();
        let source = include_str!("../../../plots/live-transcript/utterances.conduit");
        let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
        let expanded = conduit_plot::expand_canonical_plot_for_authoring(
            &checked,
            "recognize-utterances",
            &profile,
        )
        .unwrap()
        .expanded;
        let kinds = expanded
            .gears
            .iter()
            .map(|gear| gear.kind_id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(kinds.len(), 2);
        assert!(kinds.contains(&crate::SPEECH_RECOGNIZE_CLIPS_KIND));
        assert!(kinds.contains(&crate::SPEECH_ENDPOINT_TO_CLIPS_KIND));
        let recognition = profile
            .get(&kind_id(crate::SPEECH_RECOGNIZE_CLIPS_KIND))
            .unwrap();
        assert_eq!(
            recognition.inputs[0].temporal,
            PortTemporal::Flow { closes: true }
        );
        assert_eq!(
            recognition.outputs[0].temporal,
            PortTemporal::Flow { closes: true }
        );
    }

    #[test]
    fn streaming_front_expands_to_visible_single_shot_adapters() {
        let mut startup = StartupCatalog::new();
        let mut profile = ProfileCatalog::new();
        crate::install_speech_recognition_catalog(&mut startup, &mut profile).unwrap();
        let checked = check_syntax_document(
            &parse_syntax_document(
                "plot main (\n    >> audio: audio/pcm-frames@1...|\n    events: speech/recognition-event@1...| >>\n) {\n    recognize: speech/recognize-stream(language-request = { language: \"language/french\", variety: none(empty), variety_policy: language_sufficient(empty) })\n    audio >> recognize.audio\n    recognize.events >> events\n}",
            ),
            &startup,
        )
        .unwrap();
        let mut backs = CanonicalBackCatalog::new();
        install_single_shot_streaming_recognition_back(&startup, &profile, &mut backs).unwrap();
        let expanded = conduit_plot::expand_canonical_plot_for_authoring_with_backs(
            &checked, "main", &profile, &backs,
        )
        .unwrap()
        .expanded;
        let recognition = expanded
            .gears
            .iter()
            .find(|gear| gear.kind_id.as_str() == crate::SPEECH_RECOGNIZE_CLIP_KIND)
            .unwrap();
        let request = conduit_language::LanguageRequest::new(
            conduit_language::LanguageId::new("language/french".into()).unwrap(),
            None,
            conduit_language::LanguageVarietyPolicy::LanguageSufficient,
        )
        .unwrap();
        assert_eq!(
            recognition
                .configuration
                .iter()
                .find(|entry| entry.key == "language-request")
                .unwrap()
                .value,
            conduit_language::language_request_configuration(request).unwrap()
        );
        let kinds = expanded
            .gears
            .iter()
            .map(|gear| gear.kind_id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            kinds,
            [
                crate::SPEECH_RECOGNIZE_CLIP_KIND,
                SPEECH_RESULT_TO_EVENT_STREAM_KIND,
                SPEECH_WINDOW_TO_CLIP_KIND,
            ]
        );
    }
}
