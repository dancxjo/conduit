//! Aggregate audio work is admitted independently of per-block queue capacity.
use super::*;
pub const AUDIO_MAXIMUM_BLOCKS_KEY: &str = "maximum-blocks";
pub const AUDIO_MAXIMUM_MILLIS_KEY: &str = "maximum-audio-millis";
pub const AUDIO_STREAM_MAXIMUM_BLOCKS: u32 = 32_768;
pub const AUDIO_STREAM_MAXIMUM_MILLIS: u32 = 30_000;
fn stream_work_configuration(blocks: u64, millis: u64) -> Vec<KindConfigurationField> {
    vec![
        u64_configuration(
            AUDIO_MAXIMUM_BLOCKS_KEY,
            blocks,
            1,
            u64::from(AUDIO_STREAM_MAXIMUM_BLOCKS),
        ),
        u64_configuration(
            AUDIO_MAXIMUM_MILLIS_KEY,
            millis,
            1,
            u64::from(AUDIO_STREAM_MAXIMUM_MILLIS),
        ),
    ]
}
pub fn audio_play_contract() -> StandardKindContract {
    let mut contract = sink(
        AUDIO_PLAY_KIND,
        "Play audio",
        "Consume bounded timestamped PCM through an exact selected playback resource.",
        vec![port("audio", AUDIO_PCM_INFO_ID, PortDirection::Input)],
        audio_limits(),
    );
    contract.configuration = stream_work_configuration(3_072, 16_384);
    contract
}

/// An externally driven playback sink with finite per-block work and queue
/// storage. Duration belongs to its input stream, not a cumulative audio quota.
pub fn audio_continuous_play_contract() -> StandardKindContract {
    let mut contract = sink(
        AUDIO_CONTINUOUS_PLAY_KIND,
        "Play continuous audio",
        "Play externally supplied bounded PCM blocks until input closure or cancellation; drain on normal closure and release immediately on cancellation.",
        vec![port("audio", AUDIO_PCM_INFO_ID, PortDirection::Input)],
        CapabilityLimits {
            max_active_instances: 1,
            max_queue_items: 2,
            max_queue_bytes: 2 * (conduit_audio::MAXIMUM_PCM_FRAME_BYTES + PCM_FRAME_HEADER_ENCODED_LEN as u32),
        },
    );
    contract.inputs[0].temporal = PortTemporal::Flow { closes: true };
    contract
}

pub const AUDIO_OBSERVED_REPLY_PLAY_KIND: &str = "audio/play-observed-pcm-replies";
pub const AUDIO_OBSERVED_REPLY_PLAY_REVISION: &str =
    "conduit.std/audio-play-observed-pcm-replies@3";
pub const AUDIO_OBSERVED_REPLY_INPUT_BYTES: u32 =
    AUDIO_PLAY_ALSA_PCM_BLOCK_BYTES + conduit_audio::PCM_REPLY_EVENT_PREFIX_BYTES as u32;
pub(super) const AUDIO_OBSERVED_REPLY_QUEUE_ITEMS: u16 = 3;
pub(super) const AUDIO_OBSERVED_REPLY_QUEUE_BYTES: u32 =
    2 * AUDIO_OBSERVED_REPLY_INPUT_BYTES + conduit_audio::REPLY_PLAYBACK_COMPLETION_BYTES as u32;

/// A completion marks one reply within the Flow. Only input closure ends the Gear.
pub fn audio_observed_reply_play_contract() -> StandardKindContract {
    let mut contract = audio_play_contract();
    contract.kind_id = kind_id(AUDIO_OBSERVED_REPLY_PLAY_KIND);
    contract.plain_name = "Play and observe PCM replies".into();
    contract.summary = "Play ordered PCM replies and acknowledge each completed drain.".into();
    contract.inputs[0].value_kind = kind_id(conduit_audio::PCM_REPLY_EVENT_VALUE_KIND);
    contract.inputs[0].temporal = PortTemporal::Flow { closes: true };
    let mut completion = port(
        "completion",
        conduit_audio::REPLY_PLAYBACK_COMPLETION_VALUE_KIND,
        PortDirection::Output,
    );
    completion.temporal = PortTemporal::Flow { closes: true };
    contract.outputs.push(completion);
    contract.limits.max_queue_items = AUDIO_OBSERVED_REPLY_QUEUE_ITEMS;
    contract.limits.max_queue_bytes = AUDIO_OBSERVED_REPLY_QUEUE_BYTES;
    contract.terminal_behavior = KindTerminalBehavior::CompletesWhenInputsClose;
    contract.example = "speaker: audio/play-observed-pcm-replies".into();
    contract
}

pub fn audio_convert_pcm_profile_contract() -> StandardKindContract {
    let mut configuration = vec![
        u64_configuration(AUDIO_CONVERT_OUTPUT_RATE_KEY, 48_000, 8_000, 192_000),
        text_one_of_configuration(
            AUDIO_CONVERT_OUTPUT_LAYOUT_KEY,
            "stereo-left-right",
            &["mono", "stereo-left-right"],
        ),
    ];
    configuration.extend(stream_work_configuration(2_622, 3_000));
    StandardKindContract {
        kind_id: kind_id(AUDIO_CONVERT_PCM_PROFILE_KIND),
        plain_name: "Convert PCM profile".to_string(),
        summary: "Convert bounded PCM blocks to one explicitly selected sample rate and channel layout."
            .to_string(),
        inputs: vec![port("audio", AUDIO_PCM_INFO_ID, PortDirection::Input)],
        outputs: vec![port("converted", AUDIO_PCM_INFO_ID, PortDirection::Output)],
        configuration,
        limits: audio_limits(),
        terminal_behavior: KindTerminalBehavior::CompletesWhenInputsClose,
        hosted_implementation_required: true,
        browser_manifestation_honest: false,
        pico_manifestation_honest: false,
        example: "convert: audio/convert-pcm-profile(output-sample-rate-hz = 48000, output-channel-layout = \"stereo-left-right\")".to_string(),
    }
}

pub const AUDIO_CONVERT_PCM_REPLY_KIND: &str = "audio/convert-pcm-replies";
pub const AUDIO_CONVERT_PCM_REPLY_REVISION: &str = "conduit.std/audio-convert-pcm-replies@2";

pub fn audio_convert_pcm_reply_contract() -> StandardKindContract {
    let mut contract = audio_convert_pcm_profile_contract();
    contract.kind_id = kind_id(AUDIO_CONVERT_PCM_REPLY_KIND);
    contract.plain_name = "Convert reply PCM".into();
    contract.summary = "Convert each PCM reply while preserving its ordered completion.".into();
    contract.example = "convert: audio/convert-pcm-replies".into();
    for port in contract
        .inputs
        .iter_mut()
        .chain(contract.outputs.iter_mut())
    {
        port.value_kind = kind_id(conduit_audio::PCM_REPLY_EVENT_VALUE_KIND);
        port.temporal = PortTemporal::Flow { closes: true };
    }
    contract
}

pub const REPLY_PLAYBACK_VERIFIER_KIND: &str = "audio/verify-reply-playback";
pub const REPLY_PLAYBACK_VERIFIER_REVISION: &str = "conduit.std/audio-verify-reply-playback@1";
pub const VERIFIED_REPLY_PLAYBACK_VALUE_KIND: &str = "audio/verified-reply-playback@1";

pub fn reply_playback_verifier_contract() -> StandardKindContract {
    let mut contract = audio_observed_reply_play_contract();
    contract.kind_id = kind_id(REPLY_PLAYBACK_VERIFIER_KIND);
    contract.plain_name = "Verify reply playback".into();
    contract.summary = "Match a speaker drain to the PCM sent for the same reply.".into();
    let mut observed = contract.outputs[0].clone();
    observed.port_id = port_id("observed");
    observed.direction = PortDirection::Input;
    contract.inputs.push(observed);
    contract.outputs[0].value_kind = kind_id(VERIFIED_REPLY_PLAYBACK_VALUE_KIND);
    contract.limits.max_queue_bytes = AUDIO_OBSERVED_REPLY_INPUT_BYTES
        + 2 * conduit_audio::REPLY_PLAYBACK_COMPLETION_BYTES as u32;
    contract.hosted_implementation_required = false;
    contract.example = "verified: audio/verify-reply-playback".into();
    contract
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observed_replies_admit_a_distinct_bounded_completion_fore() {
        let contract = audio_observed_reply_play_contract();
        let kind = contract
            .clone()
            .into_semantic_contract(AUDIO_OBSERVED_REPLY_PLAY_REVISION);
        assert_eq!(contract.configuration, audio_play_contract().configuration);
        assert_eq!(
            contract.inputs[0].temporal,
            PortTemporal::Flow { closes: true }
        );
        assert_eq!(
            contract.outputs[0].temporal,
            PortTemporal::Flow { closes: true }
        );
        assert_eq!(
            kind.outputs[0].value_kind.as_str(),
            conduit_audio::REPLY_PLAYBACK_COMPLETION_VALUE_KIND
        );
        assert_eq!(
            kind.inputs[0].value_kind.as_str(),
            conduit_audio::PCM_REPLY_EVENT_VALUE_KIND
        );
        assert_eq!(
            kind.limits.max_queue_bytes,
            AUDIO_OBSERVED_REPLY_QUEUE_BYTES
        );
        let semantics = stream_semantics(AUDIO_OBSERVED_REPLY_PLAY_KIND).unwrap();
        assert_eq!(semantics.maximum_queue_bytes, kind.limits.max_queue_bytes);
        assert_eq!(
            semantics.cancellation,
            CancellationDisposition::CancelAndReleaseFiniteState
        );
        assert!(kind.semantic_laws.iter().any(|law| matches!(
            law,
            conduit_core::KindSemanticLaw::ValueContracts(contracts) if contracts.len() == 2
        )));
    }

    #[test]
    fn continuous_playback_separates_stream_lifetime_from_finite_queue_work() {
        let contract = audio_continuous_play_contract();
        assert!(contract.configuration.is_empty());
        assert_eq!(
            contract.inputs[0].temporal,
            PortTemporal::Flow { closes: true }
        );
        assert_eq!(contract.limits.max_queue_items, 2);
        assert_eq!(contract.limits.max_active_instances, 1);
        assert_eq!(
            contract.limits.max_queue_bytes,
            2 * (conduit_audio::MAXIMUM_PCM_FRAME_BYTES + PCM_FRAME_HEADER_ENCODED_LEN as u32)
        );
        let semantics = stream_semantics(AUDIO_CONTINUOUS_PLAY_KIND).unwrap();
        assert_eq!(
            semantics.pressure,
            PressureDisposition::WaitWithoutConsumption
        );
        assert_eq!(
            semantics.cancellation,
            CancellationDisposition::CancelAndReleaseFiniteState
        );
        assert_eq!(
            semantics.terminal,
            SoundTerminalBehavior::DrainsAdmittedOutputThenCompletes
        );
        assert_eq!(audio_play_contract().configuration.len(), 2);
    }
}
