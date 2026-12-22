//! Typed Fore for a 48 kHz stereo PCM block gain.
use alloc::{string::ToString, vec};
use conduit_audio::AUDIO_PCM_INFO_ID;
use conduit_core::{
    kind_id, CapabilityLimits, CheckedValueContract, FrontValueContract, FrontValueLocation,
    KindSemanticLaw, PortDirection, ValueConstraint,
};

pub const DSP_GAIN_KIND: &str = "audio/dsp/gain-block";
pub const DSP_GAIN_REVISION: &str = "conduit.audio/dsp-gain-block@1";
pub const DSP_GAIN_KEY: &str = "gain-q8";
pub const DSP_GAIN_UNITY_Q8: u64 = 256;
pub const DSP_GAIN_MAXIMUM_Q8: u64 = 4096;

pub fn dsp_gain_contract() -> crate::StandardKindContract {
    crate::StandardKindContract {
        kind_id: kind_id(DSP_GAIN_KIND),
        plain_name: "PCM block gain".to_string(),
        summary: "Scale both channels of each 48 kHz stereo PCM block using a Q8 gain.".to_string(),
        inputs: vec![crate::sound::port(
            "source-audio",
            AUDIO_PCM_INFO_ID,
            PortDirection::Input,
        )],
        outputs: vec![crate::sound::port(
            "audio",
            AUDIO_PCM_INFO_ID,
            PortDirection::Output,
        )],
        configuration: vec![crate::sound::u64_configuration(
            DSP_GAIN_KEY,
            DSP_GAIN_UNITY_Q8,
            0,
            DSP_GAIN_MAXIMUM_Q8,
        )],
        limits: CapabilityLimits {
            max_active_instances: 1,
            max_queue_items: 1,
            max_queue_bytes: crate::AUDIO_PLAY_ALSA_PCM_BLOCK_BYTES,
        },
        terminal_behavior: crate::KindTerminalBehavior::CompletesWhenInputsClose,
        hosted_implementation_required: true,
        browser_manifestation_honest: false,
        pico_manifestation_honest: false,
        example: "gain: audio/dsp/gain-block".to_string(),
    }
}

pub fn dsp_gain_semantic_contract() -> conduit_core::Kind {
    let mut kind = dsp_gain_contract().into_semantic_contract(DSP_GAIN_REVISION);
    let bytes = crate::DSP_DEMAND_PCM_BYTES;
    let pcm = CheckedValueContract::new(
        kind_id(AUDIO_PCM_INFO_ID),
        bytes,
        vec![ValueConstraint::ByteLength {
            minimum: bytes,
            maximum: bytes,
        }],
    )
    .expect("finite PCM block wire bounds");
    kind.semantic_laws
        .push(KindSemanticLaw::ValueContracts(vec![
            FrontValueContract {
                location: FrontValueLocation::Input(kind.inputs[0].port_id.clone()),
                contract: pcm.clone(),
            },
            FrontValueContract {
                location: FrontValueLocation::Output(kind.outputs[0].port_id.clone()),
                contract: pcm,
            },
        ]));
    kind
}
