//! PCM stream Fore for the checked one-pole equation.
use super::*;

pub const PCM_LOW_PASS_KIND: &str = "audio/dsp/low-pass";
pub const PCM_LOW_PASS_REVISION: &str = "conduit.audio/dsp-low-pass@1";
pub const PCM_LOW_PASS_RETENTION: &str = "retention-q14";
pub const PCM_LOW_PASS_MAX_RETENTION: u64 = 16_383;

pub fn pcm_low_pass_contract() -> StandardKindContract {
    let stream = |name, direction| PortDescriptor {
        temporal: PortTemporal::Flow { closes: true },
        ..port(name, AUDIO_PCM_INFO_ID, direction)
    };
    StandardKindContract {
        kind_id: kind_id(PCM_LOW_PASS_KIND),
        plain_name: "One-pole low-pass filter".into(),
        summary: "Filter 48 kHz mono signed PCM16 blocks of up to 2000 frames. Retention is the previous filtered sample weight in Q14 (0 to 16383). Preserve the input clock and frame intervals.".into(),
        inputs: vec![stream("source-audio", PortDirection::Input)],
        outputs: vec![stream("audio", PortDirection::Output)],
        configuration: vec![u64_configuration(PCM_LOW_PASS_RETENTION, 8192, 0, PCM_LOW_PASS_MAX_RETENTION)],
        limits: CapabilityLimits {
            max_active_instances: 8,
            max_queue_items: 1,
            max_queue_bytes: AUDIO_CONTINUOUS_TONE_PCM_BLOCK_BYTES,
        },
        terminal_behavior: KindTerminalBehavior::CompletesWhenInputsClose,
        hosted_implementation_required: true,
        browser_manifestation_honest: false,
        pico_manifestation_honest: false,
        example: "filter: audio/dsp/low-pass(retention-q14 = 8192)".into(),
    }
}
