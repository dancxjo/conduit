//! Typed Fore for the ordinary finite render-demand instrument.
use crate::{AUDIO_RENDER_BLOCK_FRAMES, AUDIO_RENDER_MAXIMUM_BLOCKS};
use alloc::{string::ToString, vec};
use conduit_audio::{
    AUDIO_PCM_INFO_ID, AUDIO_RENDER_DEMAND_ENCODED_LEN, AUDIO_RENDER_DEMAND_INFO_ID,
};
use conduit_core::{kind_id, CapabilityLimits, PortDirection};

pub const DSP_DEMAND_KIND: &str = "audio/dsp/render-periodic";
pub const DSP_DEMAND_REVISION: &str = "conduit.audio/dsp-render-periodic@1";
pub const DSP_DEMAND_MAXIMUM_FRAMES: u32 =
    AUDIO_RENDER_MAXIMUM_BLOCKS as u32 * AUDIO_RENDER_BLOCK_FRAMES as u32;
pub const DSP_DEMAND_PCM_BYTES: u32 =
    conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN as u32 + 4 * AUDIO_RENDER_BLOCK_FRAMES as u32;

pub fn dsp_demand_contract() -> crate::StandardKindContract {
    crate::StandardKindContract {
        kind_id: kind_id(DSP_DEMAND_KIND),
        plain_name: "Render periodic instrument".to_string(),
        summary:
            "Render a finite 440 Hz periodic instrument as 48 kHz stereo PCM on exact demands."
                .to_string(),
        inputs: vec![crate::sound::port(
            "render",
            AUDIO_RENDER_DEMAND_INFO_ID,
            PortDirection::Input,
        )],
        outputs: vec![crate::sound::port(
            "audio",
            AUDIO_PCM_INFO_ID,
            PortDirection::Output,
        )],
        configuration: vec![],
        limits: CapabilityLimits {
            max_active_instances: 1,
            max_queue_items: 1,
            max_queue_bytes: crate::AUDIO_PLAY_ALSA_PCM_BLOCK_BYTES,
        },
        terminal_behavior: crate::KindTerminalBehavior::CompletesWhenInputsClose,
        hosted_implementation_required: true,
        browser_manifestation_honest: false,
        pico_manifestation_honest: false,
        example: "instrument: audio/dsp/render-periodic".to_string(),
    }
}

pub fn dsp_demand_semantic_contract() -> conduit_core::Kind {
    use conduit_core::{
        CheckedValueContract, FrontValueContract, FrontValueLocation, KindSemanticLaw,
        ValueConstraint,
    };
    let mut kind = dsp_demand_contract().into_semantic_contract(DSP_DEMAND_REVISION);
    let exact = |kind, bytes| {
        CheckedValueContract::new(
            kind,
            bytes,
            vec![ValueConstraint::ByteLength {
                minimum: bytes,
                maximum: bytes,
            }],
        )
        .expect("finite instrument wire bounds")
    };
    kind.semantic_laws
        .push(KindSemanticLaw::ValueContracts(vec![
            FrontValueContract {
                location: FrontValueLocation::Input(kind.inputs[0].port_id.clone()),
                contract: exact(
                    kind.inputs[0].value_kind.clone(),
                    AUDIO_RENDER_DEMAND_ENCODED_LEN as u32,
                ),
            },
            FrontValueContract {
                location: FrontValueLocation::Output(kind.outputs[0].port_id.clone()),
                contract: exact(kind.outputs[0].value_kind.clone(), DSP_DEMAND_PCM_BYTES),
            },
        ]));
    kind
}
