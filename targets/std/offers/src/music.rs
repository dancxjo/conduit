//! Exact sound and music implementation offers owned by the hosted std Host.

use conduit_audio::{
    AUDIO_PCM_INFO_ID, CONTROL_EVENT_ENCODED_LEN, MUSIC_CONTROL_INFO_ID, MUSIC_NOTE_INFO_ID,
    NOTE_EVENT_ENCODED_LEN,
};
use conduit_core::{
    kind_id, resource_requirement, ArtifactId, AuthorityContractId, AuthorityRequirement, Back,
    BackOfferBuilder, CapabilityId, CapabilityOffer, ExecutionProfileId, HostCallContractId,
    HostCallRequirement, ImplementationId, MAXIMUM_STRUCTURED_CANONICAL_BYTES,
};

pub const MUSIC_PLAY_MIDI_PROFILE: &str = "std/midi1-channel-12tet-a440-output@1";
pub const MUSIC_PLAY_MIDI_IMPLEMENTATION: &str = "std/kernel-music-play-midi1@1";
pub const MUSIC_PLAY_MIDI_ARTIFACT: &str = "conduit-std-host/music-play-midi1@1";
pub const MUSIC_PLAY_MIDI_NOTE_OPERATION: &str = "conduit.host/midi1-output-note@1";
pub const MUSIC_PLAY_MIDI_CONTROL_OPERATION: &str = "conduit.host/midi1-output-control@1";
pub const MIDI_OUTPUT_RESOURCE_CLASS: &str = "conduit.resource/midi-output@1";
pub const MIDI_OUTPUT_AUTHORITY_CONTRACT: &str = "conduit.authority/midi-output@1";

pub const MUSIC_SYNTH_REFERENCE_PROFILE: &str = "conduit.reference/music-synth-fixed-q16@1";
pub const MUSIC_SYNTH_REFERENCE_IMPLEMENTATION: &str = "std/kernel-music-synth-fixed-q16@1";
pub const MUSIC_SYNTH_REFERENCE_ARTIFACT: &str = "conduit-std-host/music-synth-fixed-q16@1";
pub const MUSIC_SYNTH_HOST_CALL: &str = "conduit.host/music-synth-render-fixed-q16@1";

pub const AUDIO_PLAY_ALSA_HW_PROFILE: &str = "std/alsa-hw-s16le-48000-stereo-p256-b1024@1";
pub const AUDIO_PLAY_ALSA_HW_IMPLEMENTATION: &str = "std/kernel-audio-play-alsa-hw@1";
pub const AUDIO_PLAY_ALSA_HW_ARTIFACT: &str = "conduit-std-host/alsa-aplay-hw@1";
pub const AUDIO_CONTINUOUS_PLAY_ALSA_IMPLEMENTATION: &str =
    "std/kernel-audio-continuous-play-alsa-hw@1";
pub const AUDIO_CONTINUOUS_PLAY_ALSA_CAPABILITY: &str = "audio-continuous-play-alsa-hw";
pub const AUDIO_PLAY_ALSA_HW_OPERATION: &str = "conduit.host/audio-play-alsa-hw@1";
pub const AUDIO_PLAYBACK_RESOURCE_CLASS: &str = "conduit.resource/audio-playback-alsa-hw@1";
pub const AUDIO_PLAYBACK_AUTHORITY_CONTRACT: &str = "conduit.authority/audio-playback@1";
pub const AUDIO_TONE_STD_PROFILE: &str = "std/audio-tone-fixed-s16le-mono-48000-f16@1";
pub const AUDIO_TONE_STD_IMPLEMENTATION: &str = "std/kernel-audio-tone@1";
pub const AUDIO_TONE_STD_ARTIFACT: &str = "conduit-std-host/audio-tone@1";
pub const AUDIO_WAV_ARTIFACT_PROFILE: &str = "std/wav-artifact-s16le-48000-stereo@1";
pub const AUDIO_WAV_ARTIFACT_IMPLEMENTATION: &str = "std/kernel-audio-write-wav@1";
pub const AUDIO_WAV_ARTIFACT_ARTIFACT: &str = "conduit-std-host/wav-artifact@1";
pub const AUDIO_WAV_ARTIFACT_OPERATION: &str = "conduit.host/audio-wav-write@1";
pub const AUDIO_WAV_ARTIFACT_RESOURCE_CLASS: &str = "conduit.resource/storage/artifact@1";
pub const AUDIO_WAV_ARTIFACT_AUTHORITY_CONTRACT: &str = "conduit.authority/artifact-write@1";
pub const AUDIO_CONVERT_PCM_PROFILE: &str = "std/pcm-s16le-mono-22050-to-stereo-48000@1";
pub const AUDIO_CONVERT_PCM_FLOW_IMPLEMENTATION: &str =
    "std/kernel-pcm-flow-nearest-s16le-mono-22050-to-stereo-48000@1";
pub const AUDIO_CONVERT_PCM_IMPLEMENTATION: &str =
    "std/kernel-pcm-nearest-s16le-mono-22050-to-stereo-48000@1";
pub const AUDIO_CONVERT_PCM_ARTIFACT: &str = "conduit-std-host/pcm-profile-conversion@1";
pub const AUDIO_CONVERT_PCM_OPERATION: &str = "conduit.host/pcm-profile-convert@1";
pub const AUDIO_CONVERT_PCM_INPUT_MAXIMUM_BYTES: u32 = 131_072;
pub const AUDIO_CONVERT_PCM_INPUT_FRAMES_PER_BLOCK: u16 = 100;
pub const AUDIO_CONVERT_PCM_MAXIMUM_INPUT_BYTES: u32 = conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN
    as u32
    + AUDIO_CONVERT_PCM_INPUT_FRAMES_PER_BLOCK as u32 * 2;
pub const AUDIO_CONVERT_PCM_OUTPUT_FRAMES: u16 =
    ((AUDIO_CONVERT_PCM_INPUT_FRAMES_PER_BLOCK as u32 * 48_000).div_ceil(22_050)) as u16;
const _: () = assert!(
    AUDIO_CONVERT_PCM_OUTPUT_FRAMES <= conduit_semantic_catalog::AUDIO_PLAY_ALSA_PERIOD_FRAMES
);
pub const AUDIO_CONVERT_PCM_MAXIMUM_OUTPUT_BLOCKS: u16 = (AUDIO_CONVERT_PCM_INPUT_MAXIMUM_BYTES / 2)
    .div_ceil(AUDIO_CONVERT_PCM_INPUT_FRAMES_PER_BLOCK as u32)
    as u16;
pub const AUDIO_CONVERT_PCM_MAXIMUM_OUTPUT_BYTES: u32 =
    conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN as u32 + AUDIO_CONVERT_PCM_OUTPUT_FRAMES as u32 * 4;

pub const MUSIC_INPUT_MIDI_PROFILE: &str = "std/midi1-raw-input-monotonic-us@1";
pub const MUSIC_INPUT_MIDI_IMPLEMENTATION: &str = "std/kernel-music-input-midi1@1";
pub const MUSIC_INPUT_MIDI_ARTIFACT: &str = "conduit-std-host/music-input-midi1@1";
pub const MUSIC_INPUT_MIDI_OPERATION: &str = "conduit.host/midi1-input-next-observation@1";
pub const MIDI_INPUT_RESOURCE_CLASS: &str = "conduit.resource/midi-input@1";
pub const MIDI_INPUT_AUTHORITY_CONTRACT: &str = "conduit.authority/midi-input@1";

pub const INSTRUMENT_MAP_STD_PROFILE: &str = "std/instrument-map-kernel@1";
pub const INSTRUMENT_MAP_STD_IMPLEMENTATION: &str = "std/kernel-music-instrument-map@1";
pub const INSTRUMENT_MAP_STD_ARTIFACT: &str = "conduit-std-host/music-instrument-map@1";
pub const RHYTHM_COMPARE_STD_PROFILE: &str = "std/music-rhythm-compare-kernel-hosted@1";
pub const RHYTHM_COMPARE_STD_IMPLEMENTATION: &str = "std/kernel-music-rhythm-compare@1";
pub const RHYTHM_COMPARE_STD_ARTIFACT: &str = "conduit-std-host/music-rhythm-compare@1";
pub const RHYTHM_PERFORMANCE_HOST_CALL: &str = "conduit.host/music-rhythm-performance@1";
pub const RHYTHM_REFERENCE_HOST_CALL: &str = "conduit.host/music-rhythm-reference@1";
pub const RHYTHM_DRAIN_HOST_CALL: &str = "conduit.host/music-rhythm-drain@1";

pub fn music_play_midi_offer() -> CapabilityOffer {
    let contract = conduit_semantic_catalog::music_play_contract();
    let operations = [
        (
            MUSIC_PLAY_MIDI_CONTROL_OPERATION,
            MUSIC_CONTROL_INFO_ID,
            CONTROL_EVENT_ENCODED_LEN,
        ),
        (
            MUSIC_PLAY_MIDI_NOTE_OPERATION,
            MUSIC_NOTE_INFO_ID,
            NOTE_EVENT_ENCODED_LEN,
        ),
    ];
    conduit_semantic_catalog::realization_offer(
        contract,
        conduit_semantic_catalog::MUSIC_PLAY_REVISION,
        identity(
            "music-play-midi1",
            MUSIC_PLAY_MIDI_PROFILE,
            MUSIC_PLAY_MIDI_IMPLEMENTATION,
            MUSIC_PLAY_MIDI_ARTIFACT,
        ),
        operations
            .iter()
            .map(|(id, kind, bytes)| HostCallRequirement {
                contract_id: HostCallContractId::from(*id),
                target_kind: Some(kind_id(kind)),
                maximum_in_flight: 1,
                maximum_input_bytes: *bytes as u32,
                maximum_output_bytes: 0,
            })
            .collect(),
        vec![resource_requirement(MIDI_OUTPUT_RESOURCE_CLASS, 1)],
        operations
            .iter()
            .map(|(id, kind, _)| AuthorityRequirement {
                contract_id: AuthorityContractId::from(MIDI_OUTPUT_AUTHORITY_CONTRACT),
                host_call_contract_id: HostCallContractId::from(*id),
                subject_kind: kind_id(kind),
            })
            .collect(),
    )
}

pub fn music_synth_reference_offer() -> CapabilityOffer {
    let contract = conduit_semantic_catalog::music_synth_contract();
    conduit_semantic_catalog::realization_offer(
        contract,
        conduit_semantic_catalog::MUSIC_SYNTH_REVISION,
        identity(
            "music-synth-fixed-q16",
            MUSIC_SYNTH_REFERENCE_PROFILE,
            MUSIC_SYNTH_REFERENCE_IMPLEMENTATION,
            MUSIC_SYNTH_REFERENCE_ARTIFACT,
        ),
        vec![HostCallRequirement {
            contract_id: HostCallContractId::from(MUSIC_SYNTH_HOST_CALL),
            target_kind: Some(kind_id(AUDIO_PCM_INFO_ID)),
            maximum_in_flight: 1,
            maximum_input_bytes: NOTE_EVENT_ENCODED_LEN.max(CONTROL_EVENT_ENCODED_LEN) as u32,
            maximum_output_bytes: conduit_semantic_catalog::MUSIC_SYNTH_PCM_BLOCK_BYTES,
        }],
        Vec::new(),
        Vec::new(),
    )
}

pub fn audio_play_alsa_hw_offer() -> CapabilityOffer {
    playback_offer(PlaybackContract::Finite)
}

pub fn audio_continuous_play_alsa_offer() -> CapabilityOffer {
    playback_offer(PlaybackContract::Continuous)
}

pub const AUDIO_PLAY_PCM_REPLY_IMPLEMENTATION: &str = "std/kernel-alsa-pcm-replies@1";
pub const AUDIO_OBSERVED_REPLY_PLAY_CAPABILITY: &str = "audio-play-observed-pcm-replies";
pub const AUDIO_OBSERVED_REPLY_PLAY_IMPLEMENTATION: &str = "std/kernel-alsa-observed-pcm-replies@1";
pub const AUDIO_OBSERVED_REPLY_PLAY_OPERATION: &str = "conduit.host/alsa-observed-pcm-reply-play@1";
pub const AUDIO_PLAY_PCM_REPLY_OPERATION: &str = "conduit.host/alsa-pcm-reply-play@1";
pub const AUDIO_PLAY_PCM_REPLY_INPUT_BYTES: u32 =
    conduit_semantic_catalog::AUDIO_PLAY_REPLY_ALSA_BLOCK_BYTES;

enum PlaybackContract {
    Finite,
    Continuous,
    Reply,
    ObservedReply,
}

pub fn audio_play_pcm_reply_alsa_offer() -> CapabilityOffer {
    playback_offer(PlaybackContract::Reply)
}

pub fn audio_observed_reply_play_alsa_offer() -> CapabilityOffer {
    playback_offer(PlaybackContract::ObservedReply)
}

fn playback_offer(mode: PlaybackContract) -> CapabilityOffer {
    let (contract, revision, capability, implementation) = match mode {
        PlaybackContract::Continuous => (
            conduit_semantic_catalog::audio_continuous_play_contract(),
            conduit_semantic_catalog::AUDIO_CONTINUOUS_PLAY_REVISION,
            AUDIO_CONTINUOUS_PLAY_ALSA_CAPABILITY,
            AUDIO_CONTINUOUS_PLAY_ALSA_IMPLEMENTATION,
        ),
        PlaybackContract::Finite => (
            conduit_semantic_catalog::audio_play_contract(),
            conduit_semantic_catalog::AUDIO_PLAY_REVISION,
            "audio-play-alsa-hw",
            AUDIO_PLAY_ALSA_HW_IMPLEMENTATION,
        ),
        PlaybackContract::Reply => (
            conduit_semantic_catalog::audio_play_pcm_reply_contract(),
            conduit_semantic_catalog::AUDIO_PLAY_PCM_REPLY_REVISION,
            "audio-play-pcm-replies",
            AUDIO_PLAY_PCM_REPLY_IMPLEMENTATION,
        ),
        PlaybackContract::ObservedReply => (
            conduit_semantic_catalog::audio_observed_reply_play_contract(),
            conduit_semantic_catalog::AUDIO_OBSERVED_REPLY_PLAY_REVISION,
            AUDIO_OBSERVED_REPLY_PLAY_CAPABILITY,
            AUDIO_OBSERVED_REPLY_PLAY_IMPLEMENTATION,
        ),
    };
    let observes_reply = matches!(mode, PlaybackContract::ObservedReply);
    let plays_replies = matches!(
        mode,
        PlaybackContract::Reply | PlaybackContract::ObservedReply
    );
    let (operation, input_kind, input_bytes) = if plays_replies {
        (
            if observes_reply {
                AUDIO_OBSERVED_REPLY_PLAY_OPERATION
            } else {
                AUDIO_PLAY_PCM_REPLY_OPERATION
            },
            conduit_audio::PCM_REPLY_EVENT_VALUE_KIND,
            AUDIO_PLAY_PCM_REPLY_INPUT_BYTES,
        )
    } else {
        (
            AUDIO_PLAY_ALSA_HW_OPERATION,
            AUDIO_PCM_INFO_ID,
            conduit_semantic_catalog::AUDIO_PLAY_ALSA_PCM_BLOCK_BYTES,
        )
    };
    conduit_semantic_catalog::realization_offer(
        contract,
        revision,
        identity(
            capability,
            if observes_reply {
                "std/alsa-hw-s16le-48000-stereo-p2048-observed-replies@1"
            } else if plays_replies {
                "std/alsa-hw-s16le-48000-stereo-p2048-replies@1"
            } else {
                AUDIO_PLAY_ALSA_HW_PROFILE
            },
            implementation,
            AUDIO_PLAY_ALSA_HW_ARTIFACT,
        ),
        vec![HostCallRequirement {
            contract_id: HostCallContractId::from(operation),
            target_kind: Some(kind_id(input_kind)),
            maximum_in_flight: 1,
            maximum_input_bytes: input_bytes,
            maximum_output_bytes: if observes_reply {
                conduit_audio::REPLY_PLAYBACK_COMPLETION_BYTES as u32
            } else {
                0
            },
        }],
        vec![resource_requirement(AUDIO_PLAYBACK_RESOURCE_CLASS, 1)],
        vec![AuthorityRequirement {
            contract_id: AuthorityContractId::from(AUDIO_PLAYBACK_AUTHORITY_CONTRACT),
            host_call_contract_id: HostCallContractId::from(operation),
            subject_kind: kind_id(input_kind),
        }],
    )
}

pub fn audio_tone_offer() -> CapabilityOffer {
    let contract = conduit_semantic_catalog::audio_tone_semantic_contract();
    BackOfferBuilder::new(
        contract,
        Back {
            capability_id: CapabilityId::from("audio-tone"),
            execution_profile_id: ExecutionProfileId::from(AUDIO_TONE_STD_PROFILE),
            implementation_id: ImplementationId::from(AUDIO_TONE_STD_IMPLEMENTATION),
            artifact_id: ArtifactId::from(AUDIO_TONE_STD_ARTIFACT),
            host_calls: Vec::new(),
            resource_requirements: Vec::new(),
            authority_requirements: Vec::new(),
        },
    )
    .build()
}

pub fn audio_write_wav_artifact_offer() -> CapabilityOffer {
    let contract = conduit_semantic_catalog::audio_play_contract();
    conduit_semantic_catalog::realization_offer(
        contract,
        conduit_semantic_catalog::AUDIO_PLAY_REVISION,
        identity(
            "audio-write-wav-artifact",
            AUDIO_WAV_ARTIFACT_PROFILE,
            AUDIO_WAV_ARTIFACT_IMPLEMENTATION,
            AUDIO_WAV_ARTIFACT_ARTIFACT,
        ),
        vec![HostCallRequirement {
            contract_id: HostCallContractId::from(AUDIO_WAV_ARTIFACT_OPERATION),
            target_kind: Some(kind_id(AUDIO_PCM_INFO_ID)),
            maximum_in_flight: 1,
            maximum_input_bytes: conduit_semantic_catalog::AUDIO_PLAY_ALSA_PCM_BLOCK_BYTES,
            maximum_output_bytes: 0,
        }],
        vec![resource_requirement(AUDIO_WAV_ARTIFACT_RESOURCE_CLASS, 1)],
        vec![AuthorityRequirement {
            contract_id: AuthorityContractId::from(AUDIO_WAV_ARTIFACT_AUTHORITY_CONTRACT),
            host_call_contract_id: HostCallContractId::from(AUDIO_WAV_ARTIFACT_OPERATION),
            subject_kind: kind_id(AUDIO_PCM_INFO_ID),
        }],
    )
}

pub fn audio_convert_pcm_profile_offer() -> CapabilityOffer {
    audio_convert_pcm_profile_offer_ref().clone()
}

pub fn audio_convert_pcm_profile_offer_ref() -> &'static CapabilityOffer {
    static OFFER: std::sync::OnceLock<CapabilityOffer> = std::sync::OnceLock::new();
    OFFER.get_or_init(|| conversion_offer(false))
}

pub fn audio_convert_pcm_flow_offer() -> CapabilityOffer {
    audio_convert_pcm_flow_offer_ref().clone()
}

pub fn audio_convert_pcm_flow_offer_ref() -> &'static CapabilityOffer {
    static OFFER: std::sync::OnceLock<CapabilityOffer> = std::sync::OnceLock::new();
    OFFER.get_or_init(|| conversion_offer(true))
}

pub const AUDIO_CONVERT_PCM_REPLY_IMPLEMENTATION: &str = "std/kernel-pcm-reply-conversion@1";
pub const AUDIO_CONVERT_PCM_REPLY_OPERATION: &str = "conduit.host/pcm-reply-convert@1";
// Largest selected Ryan block that leaves headroom below the 48 kHz PCM
// envelope after conversion and makes each Cord transfer carry about 41 ms.
pub const AUDIO_CONVERT_PCM_REPLY_SOURCE_FRAMES: u16 = 900;
pub const AUDIO_CONVERT_PCM_REPLY_SOURCE_BLOCK_BYTES: u32 =
    conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN as u32
        + AUDIO_CONVERT_PCM_REPLY_SOURCE_FRAMES as u32 * 2;
pub const AUDIO_CONVERT_PCM_REPLY_OUTPUT_FRAMES: u16 =
    ((AUDIO_CONVERT_PCM_REPLY_SOURCE_FRAMES as u32 * 48_000).div_ceil(22_050)) as u16;
const _: () = assert!(
    AUDIO_CONVERT_PCM_REPLY_OUTPUT_FRAMES
        <= conduit_semantic_catalog::AUDIO_PLAY_REPLY_ALSA_MAXIMUM_FRAMES
);
pub const AUDIO_CONVERT_PCM_REPLY_INPUT_BYTES: u32 =
    AUDIO_CONVERT_PCM_REPLY_SOURCE_BLOCK_BYTES + conduit_audio::PCM_REPLY_EVENT_PREFIX_BYTES as u32;
pub const AUDIO_CONVERT_PCM_REPLY_OUTPUT_BYTES: u32 = conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN
    as u32
    + AUDIO_CONVERT_PCM_REPLY_OUTPUT_FRAMES as u32 * 4
    + conduit_audio::PCM_REPLY_EVENT_PREFIX_BYTES as u32;

pub fn audio_convert_pcm_reply_offer_ref() -> &'static CapabilityOffer {
    static OFFER: std::sync::OnceLock<CapabilityOffer> = std::sync::OnceLock::new();
    OFFER.get_or_init(|| {
        conduit_semantic_catalog::realization_offer(
            conduit_semantic_catalog::audio_convert_pcm_reply_contract(),
            conduit_semantic_catalog::AUDIO_CONVERT_PCM_REPLY_REVISION,
            identity(
                "audio-convert-pcm-replies",
                "std/pcm-22050-mono-to-48000-stereo-p900-replies@1",
                AUDIO_CONVERT_PCM_REPLY_IMPLEMENTATION,
                "conduit-std-host/pcm-reply-conversion@1",
            ),
            vec![HostCallRequirement {
                contract_id: HostCallContractId::from(AUDIO_CONVERT_PCM_REPLY_OPERATION),
                target_kind: Some(kind_id(conduit_audio::PCM_REPLY_EVENT_VALUE_KIND)),
                maximum_in_flight: 1,
                maximum_input_bytes: AUDIO_CONVERT_PCM_REPLY_INPUT_BYTES,
                maximum_output_bytes: AUDIO_CONVERT_PCM_REPLY_OUTPUT_BYTES,
            }],
            Vec::new(),
            Vec::new(),
        )
    })
}

fn conversion_offer(flow: bool) -> CapabilityOffer {
    let (contract, revision, capability, implementation) = if flow {
        (
            conduit_semantic_catalog::audio_convert_pcm_flow_contract(),
            conduit_semantic_catalog::AUDIO_CONVERT_PCM_FLOW_REVISION,
            "audio-convert-pcm-flow",
            AUDIO_CONVERT_PCM_FLOW_IMPLEMENTATION,
        )
    } else {
        (
            conduit_semantic_catalog::audio_convert_pcm_profile_contract(),
            conduit_semantic_catalog::AUDIO_CONVERT_PCM_PROFILE_REVISION,
            "audio-convert-pcm-profile",
            AUDIO_CONVERT_PCM_IMPLEMENTATION,
        )
    };
    conduit_semantic_catalog::realization_offer(
        contract,
        revision,
        identity(
            capability,
            AUDIO_CONVERT_PCM_PROFILE,
            implementation,
            AUDIO_CONVERT_PCM_ARTIFACT,
        ),
        vec![HostCallRequirement {
            contract_id: HostCallContractId::from(AUDIO_CONVERT_PCM_OPERATION),
            target_kind: Some(kind_id(AUDIO_PCM_INFO_ID)),
            maximum_in_flight: 1,
            maximum_input_bytes: AUDIO_CONVERT_PCM_MAXIMUM_INPUT_BYTES,
            maximum_output_bytes: AUDIO_CONVERT_PCM_MAXIMUM_OUTPUT_BYTES,
        }],
        Vec::new(),
        Vec::new(),
    )
}

pub fn music_input_midi_offer() -> CapabilityOffer {
    let contract = conduit_semantic_catalog::music_input_contract();
    let operation = HostCallRequirement {
        contract_id: HostCallContractId::from(MUSIC_INPUT_MIDI_OPERATION),
        target_kind: Some(kind_id(conduit_midi::MIDI_INPUT_OBSERVATION_INFO_ID)),
        maximum_in_flight: 1,
        maximum_input_bytes: 0,
        maximum_output_bytes: conduit_midi::MIDI_INPUT_OBSERVATION_ENCODED_LEN as u32,
    };
    conduit_semantic_catalog::realization_offer(
        contract,
        conduit_semantic_catalog::MUSIC_INPUT_REVISION,
        identity(
            "music-input-midi1",
            MUSIC_INPUT_MIDI_PROFILE,
            MUSIC_INPUT_MIDI_IMPLEMENTATION,
            MUSIC_INPUT_MIDI_ARTIFACT,
        ),
        vec![operation.clone()],
        vec![resource_requirement(MIDI_INPUT_RESOURCE_CLASS, 1)],
        vec![AuthorityRequirement {
            contract_id: AuthorityContractId::from(MIDI_INPUT_AUTHORITY_CONTRACT),
            host_call_contract_id: operation.contract_id,
            subject_kind: kind_id(conduit_midi::MIDI_INPUT_OBSERVATION_INFO_ID),
        }],
    )
}

pub fn rhythm_compare_std_offer() -> CapabilityOffer {
    let contract = conduit_semantic_catalog::rhythm_compare_semantic_contract();
    let target_kind = contract.kind_id.clone();
    BackOfferBuilder::new(
        contract,
        Back {
            capability_id: CapabilityId::from("music-rhythm-compare"),
            execution_profile_id: ExecutionProfileId::from(RHYTHM_COMPARE_STD_PROFILE),
            implementation_id: ImplementationId::from(RHYTHM_COMPARE_STD_IMPLEMENTATION),
            artifact_id: ArtifactId::from(RHYTHM_COMPARE_STD_ARTIFACT),
            host_calls: [
                RHYTHM_DRAIN_HOST_CALL,
                RHYTHM_PERFORMANCE_HOST_CALL,
                RHYTHM_REFERENCE_HOST_CALL,
            ]
            .into_iter()
            .map(|id| HostCallRequirement {
                contract_id: HostCallContractId::from(id),
                target_kind: Some(target_kind.clone()),
                maximum_in_flight: 1,
                maximum_input_bytes: if id == RHYTHM_DRAIN_HOST_CALL {
                    0
                } else {
                    MAXIMUM_STRUCTURED_CANONICAL_BYTES as u32
                },
                maximum_output_bytes: MAXIMUM_STRUCTURED_CANONICAL_BYTES as u32,
            })
            .collect(),
            resource_requirements: Vec::new(),
            authority_requirements: Vec::new(),
        },
    )
    .build()
}

pub fn instrument_map_std_offer() -> CapabilityOffer {
    let contract = conduit_semantic_catalog::instrument_map_semantic_contract()
        .expect("portable instrument-map definition is finite");
    BackOfferBuilder::new(
        contract,
        Back {
            capability_id: CapabilityId::from("music-instrument-map"),
            execution_profile_id: ExecutionProfileId::from(INSTRUMENT_MAP_STD_PROFILE),
            implementation_id: ImplementationId::from(INSTRUMENT_MAP_STD_IMPLEMENTATION),
            artifact_id: ArtifactId::from(INSTRUMENT_MAP_STD_ARTIFACT),
            host_calls: Vec::new(),
            resource_requirements: Vec::new(),
            authority_requirements: Vec::new(),
        },
    )
    .build()
}

fn identity<'a>(
    capability: &'a str,
    profile: &'a str,
    implementation: &'a str,
    artifact: &'a str,
) -> conduit_semantic_catalog::RealizationOfferIdentity<'a> {
    conduit_semantic_catalog::RealizationOfferIdentity {
        capability,
        execution_profile: profile,
        implementation,
        artifact,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_offers_preserve_portable_fronts_and_exact_effects() {
        let midi = music_play_midi_offer();
        assert_eq!(
            midi.inputs,
            conduit_semantic_catalog::music_play_contract().inputs
        );
        assert_eq!(midi.host_calls.len(), 2);
        assert_eq!(midi.authority_requirements.len(), 2);
        let input = music_input_midi_offer();
        assert_eq!(
            input.outputs,
            conduit_semantic_catalog::music_input_contract().outputs
        );
        assert_eq!(input.resource_requirements.len(), 1);
        assert_eq!(input.authority_requirements.len(), 1);
        let audio = audio_play_alsa_hw_offer();
        assert_eq!(
            audio.host_calls[0].maximum_input_bytes,
            conduit_semantic_catalog::AUDIO_PLAY_ALSA_PCM_BLOCK_BYTES
        );
        assert_eq!(audio.resource_requirements.len(), 1);
        assert_eq!(audio.authority_requirements.len(), 1);
        let synth = music_synth_reference_offer();
        assert_eq!(
            synth.outputs,
            conduit_semantic_catalog::music_synth_contract().outputs
        );
        let conversion = audio_convert_pcm_profile_offer();
        assert_eq!(
            conversion.inputs,
            conduit_semantic_catalog::audio_convert_pcm_profile_contract().inputs
        );
        assert_eq!(conversion.host_calls.len(), 1);

        for (offer, contract) in [
            (
                rhythm_compare_std_offer(),
                conduit_semantic_catalog::rhythm_compare_semantic_contract(),
            ),
            (
                instrument_map_std_offer(),
                conduit_semantic_catalog::instrument_map_semantic_contract().unwrap(),
            ),
        ] {
            assert_eq!(offer.startup_parameters, contract.startup_parameters);
            assert_eq!(offer.shorthand, contract.shorthand);
            assert_eq!(offer.kind_id, contract.kind_id);
            assert_eq!(
                offer.kind_contract_revision,
                contract.kind_contract_revision
            );
            assert_eq!(offer.inputs, contract.inputs);
            assert_eq!(offer.outputs, contract.outputs);
            assert_eq!(offer.limits, contract.limits);
        }
    }
}
