//! The explicit PCM-to-utterance Flow boundary used by clip recognizers.

use conduit_core::{
    kind_id, port_id, ConfigurationValue, FrontStartupParameter, Kind, KindConfigurationField,
    KindConfigurationRule, KindIdentity, PortDescriptor, PortDirection, PortTemporal,
};

pub const SPEECH_ENDPOINT_TRAILING_FRAMES: &str = "trailing-silence-frames";
pub const SPEECH_ENDPOINT_DEFAULT_TRAILING_FRAMES: u64 = 80;
pub const SPEECH_ENDPOINT_MINIMUM_TRAILING_FRAMES: u64 = 40;
pub const SPEECH_ENDPOINT_MAXIMUM_TRAILING_FRAMES: u64 = 120;

pub const SPEECH_ENDPOINT_KIND: &str = "speech/endpoint-windows";

pub fn speech_endpoint_contract() -> Kind {
    let port = |name, value_kind, direction| PortDescriptor {
        port_id: port_id(name),
        value_kind: kind_id(value_kind),
        direction,
        temporal: PortTemporal::Flow { closes: true },
        abnormal_kind: None,
    };
    Kind {
        startup_parameters: vec![FrontStartupParameter {
            name: SPEECH_ENDPOINT_TRAILING_FRAMES.into(),
            value_type: kind_id("value/count"),
            has_default: true,
        }],
        shorthand: None,
        kind_id: kind_id(SPEECH_ENDPOINT_KIND),
        kind_contract_revision: KindIdentity::from("conduit.speech/endpoint-windows@2"),
        inputs: vec![port(
            "frames",
            conduit_audio::AUDIO_PCM_INFO_ID,
            PortDirection::Input,
        )],
        outputs: vec![port(
            "clip",
            conduit_audio::AUDIO_PCM_CLIP_INFO_ID,
            PortDirection::Output,
        )],
        configuration: vec![KindConfigurationField {
            key: SPEECH_ENDPOINT_TRAILING_FRAMES.into(),
            default_value: ConfigurationValue::U64(SPEECH_ENDPOINT_DEFAULT_TRAILING_FRAMES),
            rule: KindConfigurationRule::U64Range {
                minimum: SPEECH_ENDPOINT_MINIMUM_TRAILING_FRAMES,
                maximum: SPEECH_ENDPOINT_MAXIMUM_TRAILING_FRAMES,
            },
        }],
        semantic_laws: Default::default(),
        limits: crate::speech_window_to_clip_limits(),
    }
}
