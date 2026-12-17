//! The explicit PCM-to-utterance Flow boundary used by clip recognizers.

use conduit_core::{
    kind_id, port_id, Kind, KindIdentity, PortDescriptor, PortDirection, PortTemporal,
};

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
        startup_parameters: Vec::new(),
        shorthand: None,
        kind_id: kind_id(SPEECH_ENDPOINT_KIND),
        kind_contract_revision: KindIdentity::from("conduit.speech/endpoint-windows@1"),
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
        configuration: Default::default(),
        semantic_laws: Default::default(),
        limits: crate::speech_window_to_clip_limits(),
    }
}
