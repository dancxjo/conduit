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
pub const AUDIO_SPEAKER_BOUNDED_SPEECH_BASE_IMPLEMENTATION: &str =
    "std/alsa-speaker-bounded-speech@1";
pub const AUDIO_PLAY_ALSA_HW_ARTIFACT: &str = "conduit-std-host/alsa-aplay-hw@1";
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
pub const WAV_ARTIFACT_BASE: &str = "storage/wav-artifact";
pub const WAV_ARTIFACT_DRIVER: &str = "std/hosted-wav-artifact@1";
pub const AUDIO_WAV_ARTIFACT_RESOURCE_CLASS: &str = "conduit.resource/storage/artifact@1";
pub const AUDIO_WAV_ARTIFACT_AUTHORITY_CONTRACT: &str = "conduit.authority/artifact-write@1";
pub const AUDIO_CONVERT_PCM_PROFILE: &str = "std/pcm-s16le-mono-22050-to-stereo-48000@2";
pub const AUDIO_CONVERT_PCM_IMPLEMENTATION: &str =
    "std/kernel-pcm-nearest-s16le-mono-22050-to-stereo-48000@2";
pub const AUDIO_CONVERT_PCM_ARTIFACT: &str = "conduit-std-host/pcm-profile-conversion@2";
pub const AUDIO_CONVERT_PCM_OPERATION: &str = "conduit.host/pcm-profile-convert@1";
pub const AUDIO_CONVERT_PCM_INPUT_MAXIMUM_BYTES: u32 = 131_072;
/// Keep one converted block within the admitted 256-frame ALSA period.
pub const AUDIO_CONVERT_PCM_INPUT_FRAMES_PER_BLOCK: u16 = 117;
pub const AUDIO_CONVERT_PCM_MAXIMUM_INPUT_BYTES: u32 = conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN
    as u32
    + AUDIO_CONVERT_PCM_INPUT_FRAMES_PER_BLOCK as u32 * 2;
pub const AUDIO_CONVERT_PCM_OUTPUT_FRAMES: u16 =
    (AUDIO_CONVERT_PCM_INPUT_FRAMES_PER_BLOCK as u32 * 48_000).div_ceil(22_050) as u16;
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
    let contract = conduit_semantic_catalog::audio_play_contract();
    conduit_semantic_catalog::realization_offer(
        contract,
        conduit_semantic_catalog::AUDIO_PLAY_REVISION,
        identity(
            "audio-play-alsa-hw",
            AUDIO_PLAY_ALSA_HW_PROFILE,
            AUDIO_PLAY_ALSA_HW_IMPLEMENTATION,
            AUDIO_PLAY_ALSA_HW_ARTIFACT,
        ),
        vec![HostCallRequirement {
            contract_id: HostCallContractId::from(AUDIO_PLAY_ALSA_HW_OPERATION),
            target_kind: Some(kind_id(AUDIO_PCM_INFO_ID)),
            maximum_in_flight: 1,
            maximum_input_bytes: conduit_semantic_catalog::AUDIO_PLAY_ALSA_PCM_BLOCK_BYTES,
            maximum_output_bytes: 0,
        }],
        vec![resource_requirement(AUDIO_PLAYBACK_RESOURCE_CLASS, 1)],
        vec![AuthorityRequirement {
            contract_id: AuthorityContractId::from(AUDIO_PLAYBACK_AUTHORITY_CONTRACT),
            host_call_contract_id: HostCallContractId::from(AUDIO_PLAY_ALSA_HW_OPERATION),
            subject_kind: kind_id(AUDIO_PCM_INFO_ID),
        }],
    )
}

pub const AUDIO_OBSERVED_REPLY_PLAY_IMPLEMENTATION: &str =
    "std/kernel-audio-play-observed-replies@5";
pub const AUDIO_OBSERVED_REPLY_PLAY_OPERATION: &str = "conduit.host/audio-play-observed-reply@3";

pub fn audio_observed_reply_play_offer() -> CapabilityOffer {
    let contract = conduit_semantic_catalog::audio_observed_reply_play_contract();
    let subject = kind_id(conduit_audio::PCM_REPLY_EVENT_VALUE_KIND);
    conduit_semantic_catalog::realization_offer(
        contract,
        conduit_semantic_catalog::AUDIO_OBSERVED_REPLY_PLAY_REVISION,
        identity(
            "audio-play-observed-pcm-replies",
            "std/alsa-hw-s16le-48000-stereo-p256-staged-replies@5",
            AUDIO_OBSERVED_REPLY_PLAY_IMPLEMENTATION,
            "conduit-std-host/alsa-observed-replies@5",
        ),
        vec![HostCallRequirement {
            contract_id: HostCallContractId::from(AUDIO_OBSERVED_REPLY_PLAY_OPERATION),
            target_kind: Some(subject.clone()),
            maximum_in_flight: 1,
            maximum_input_bytes: conduit_semantic_catalog::AUDIO_OBSERVED_REPLY_INPUT_BYTES,
            maximum_output_bytes: conduit_audio::REPLY_PLAYBACK_COMPLETION_BYTES as u32,
        }],
        vec![resource_requirement(AUDIO_PLAYBACK_RESOURCE_CLASS, 1)],
        vec![AuthorityRequirement {
            contract_id: AuthorityContractId::from(AUDIO_PLAYBACK_AUTHORITY_CONTRACT),
            host_call_contract_id: HostCallContractId::from(AUDIO_OBSERVED_REPLY_PLAY_OPERATION),
            subject_kind: subject,
        }],
    )
}

pub const REPLY_PLAYBACK_VERIFIER_IMPLEMENTATION: &str = "std/kernel-verify-reply-playback@1";

pub fn reply_playback_verifier_offer() -> CapabilityOffer {
    conduit_semantic_catalog::realization_offer(
        conduit_semantic_catalog::reply_playback_verifier_contract(),
        conduit_semantic_catalog::REPLY_PLAYBACK_VERIFIER_REVISION,
        identity(
            "audio-verify-reply-playback",
            "std/verify-reply-playback-s16le-48000-stereo@1",
            REPLY_PLAYBACK_VERIFIER_IMPLEMENTATION,
            "conduit-std-host/verify-reply-playback@1",
        ),
        Vec::new(),
        Vec::new(),
        Vec::new(),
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
    let contract = conduit_semantic_catalog::audio_convert_pcm_profile_contract();
    conduit_semantic_catalog::realization_offer(
        contract,
        conduit_semantic_catalog::AUDIO_CONVERT_PCM_PROFILE_REVISION,
        identity(
            "audio-convert-pcm-profile",
            AUDIO_CONVERT_PCM_PROFILE,
            AUDIO_CONVERT_PCM_IMPLEMENTATION,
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

pub const AUDIO_CONVERT_PCM_REPLY_IMPLEMENTATION: &str = "std/audio-convert-pcm-replies@2";
pub const AUDIO_CONVERT_PCM_REPLY_OPERATION: &str = "conduit.host/pcm-reply-profile-convert@2";
pub const AUDIO_CONVERT_PCM_REPLY_INPUT_BYTES: u32 =
    AUDIO_CONVERT_PCM_MAXIMUM_INPUT_BYTES + conduit_audio::PCM_REPLY_EVENT_PREFIX_BYTES as u32;
pub const AUDIO_CONVERT_PCM_REPLY_OUTPUT_BYTES: u32 =
    AUDIO_CONVERT_PCM_MAXIMUM_OUTPUT_BYTES + conduit_audio::PCM_REPLY_EVENT_PREFIX_BYTES as u32;

pub fn audio_convert_pcm_reply_offer() -> CapabilityOffer {
    conduit_semantic_catalog::realization_offer(
        conduit_semantic_catalog::audio_convert_pcm_reply_contract(),
        conduit_semantic_catalog::AUDIO_CONVERT_PCM_REPLY_REVISION,
        identity(
            "audio-convert-pcm-replies",
            "std/audio-convert-pcm-replies-p117@2",
            AUDIO_CONVERT_PCM_REPLY_IMPLEMENTATION,
            "conduit-std-host/audio-convert-pcm-replies@2",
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
