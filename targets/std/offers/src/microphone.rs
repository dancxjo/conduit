//! Exact hosted ALSA microphone clip and finite PCM source offers.

use conduit_core::{
    ArtifactId, AuthorityContractId, AuthorityRequirement, Back, BackOfferBuilder, CapabilityId,
    CapabilityOffer, ExecutionProfileId, HostCallContractId, HostCallRequirement, ImplementationId,
    kind_id, resource_requirement,
};

pub const MICROPHONE_CLIP_PROFILE: &str = "std/alsa-microphone-clip-s16le-16000-mono@1";
pub const MICROPHONE_CLIP_IMPLEMENTATION: &str = "std/alsa-microphone-clip@1";
pub const MICROPHONE_CLIP_ARTIFACT: &str = "conduit-std-host/alsa-microphone-clip@1";
pub const CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION: &str = "std/alsa-plug-microphone-clip@1";
pub const CONVERTED_MICROPHONE_CLIP_PROFILE: &str =
    "std/alsa-plug-microphone-clip-s16le-16000-mono@1";
pub const CONVERTED_MICROPHONE_CLIP_ARTIFACT: &str = "conduit-std-host/alsa-plug-microphone-clip@1";
pub const MICROPHONE_CLIP_OPERATION: &str = "conduit.host/capture-microphone-clip@1";
pub const MICROPHONE_CAPTURE_RESOURCE_CLASS: &str = "conduit.resource/audio-capture-alsa-hw@1";
pub const MICROPHONE_CAPTURE_AUTHORITY: &str = "conduit.authority/audio-capture@1";

pub fn microphone_clip_offer() -> CapabilityOffer {
    let operation = HostCallContractId::from(MICROPHONE_CLIP_OPERATION);
    BackOfferBuilder::new(
        conduit_semantic_catalog::microphone_clip_source_semantic_contract(),
        Back {
            capability_id: CapabilityId::from("audio-capture-alsa-microphone-clip"),
            execution_profile_id: ExecutionProfileId::from(MICROPHONE_CLIP_PROFILE),
            implementation_id: ImplementationId::from(MICROPHONE_CLIP_IMPLEMENTATION),
            artifact_id: ArtifactId::from(MICROPHONE_CLIP_ARTIFACT),
            host_calls: vec![HostCallRequirement {
                contract_id: operation.clone(),
                target_kind: Some(kind_id(conduit_audio::AUDIO_PCM_CLIP_INFO_ID)),
                maximum_in_flight: 1,
                maximum_input_bytes: 16,
                maximum_output_bytes: conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32,
            }],
            resource_requirements: vec![resource_requirement(MICROPHONE_CAPTURE_RESOURCE_CLASS, 1)],
            authority_requirements: vec![AuthorityRequirement {
                contract_id: AuthorityContractId::from(MICROPHONE_CAPTURE_AUTHORITY),
                host_call_contract_id: operation,
                subject_kind: kind_id(conduit_audio::AUDIO_PCM_CLIP_INFO_ID),
            }],
        },
    )
    .build()
}

/// ALSA plug performs explicit channel/rate conversion below the fixed PCM profile.
/// Capture authority and the physical endpoint resource remain unchanged.
pub fn converted_microphone_clip_offer() -> CapabilityOffer {
    let mut offer = microphone_clip_offer();
    offer.capability_id = "audio-capture-alsa-plug-microphone-clip".into();
    offer.implementation.implementation_id = CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION.into();
    offer.implementation.execution_profile_id = CONVERTED_MICROPHONE_CLIP_PROFILE.into();
    offer.implementation.artifact_id = CONVERTED_MICROPHONE_CLIP_ARTIFACT.into();
    offer
}

pub const FINITE_MICROPHONE_PCM_IMPLEMENTATION: &str = "std/alsa-microphone-pcm@1";
pub const CONVERTED_FINITE_MICROPHONE_PCM_IMPLEMENTATION: &str =
    "std/alsa-plug-finite-microphone-pcm@1";
pub const FINITE_MICROPHONE_PCM_OPERATION: &str = "conduit.host/pull-finite-microphone-pcm@1";
/// Forty milliseconds at the selected 16 kHz mono format.
pub const FINITE_MICROPHONE_PCM_BLOCK_FRAMES: u16 = 640;
pub const FINITE_MICROPHONE_PCM_BLOCK_BYTES: u32 = conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN
    as u32
    + 2 * FINITE_MICROPHONE_PCM_BLOCK_FRAMES as u32;

pub fn finite_microphone_pcm_offer() -> CapabilityOffer {
    finite_pcm_offer(
        "audio-capture-alsa-microphone-pcm",
        "std/alsa-microphone-pcm-s16le-16000-mono-p640@1",
        FINITE_MICROPHONE_PCM_IMPLEMENTATION,
        "conduit-std-host/alsa-microphone-pcm@1",
    )
}

pub fn converted_finite_microphone_pcm_offer() -> CapabilityOffer {
    finite_pcm_offer(
        "audio-capture-alsa-plug-finite-microphone-pcm",
        "std/alsa-plug-finite-microphone-pcm-s16le-16000-mono-p640@1",
        CONVERTED_FINITE_MICROPHONE_PCM_IMPLEMENTATION,
        "conduit-std-host/alsa-plug-finite-microphone-pcm@1",
    )
}

fn finite_pcm_offer(
    capability: &str,
    profile: &str,
    implementation: &str,
    artifact: &str,
) -> CapabilityOffer {
    let operation = HostCallContractId::from(FINITE_MICROPHONE_PCM_OPERATION);
    let pcm = kind_id(conduit_audio::AUDIO_PCM_INFO_ID);
    BackOfferBuilder::new(
        conduit_semantic_catalog::microphone_pcm_source_semantic_contract(),
        Back {
            capability_id: capability.into(),
            execution_profile_id: profile.into(),
            implementation_id: implementation.into(),
            artifact_id: artifact.into(),
            host_calls: vec![HostCallRequirement {
                contract_id: operation.clone(),
                target_kind: Some(pcm.clone()),
                maximum_in_flight: 1,
                maximum_input_bytes: 16,
                maximum_output_bytes: FINITE_MICROPHONE_PCM_BLOCK_BYTES,
            }],
            resource_requirements: vec![resource_requirement(MICROPHONE_CAPTURE_RESOURCE_CLASS, 1)],
            authority_requirements: vec![AuthorityRequirement {
                contract_id: AuthorityContractId::from(MICROPHONE_CAPTURE_AUTHORITY),
                host_call_contract_id: operation,
                subject_kind: pcm,
            }],
        },
    )
    .build()
}

pub const STOPPABLE_MICROPHONE_PCM_IMPLEMENTATION: &str =
    "std/alsa-plug-microphone-pcm-until-stop@1";
pub const START_MICROPHONE_PCM_OPERATION: &str = "conduit.host/start-microphone-pcm@1";
pub const MICROPHONE_PCM_OPERATION: &str = "conduit.host/capture-microphone-pcm@3";
// Forty milliseconds at the selected 16 kHz capture format.
pub const MICROPHONE_PCM_BLOCK_FRAMES: u16 = 640;
pub const MICROPHONE_PCM_BLOCK_BYTES: u32 =
    conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN as u32 + 2 * MICROPHONE_PCM_BLOCK_FRAMES as u32;

pub fn stoppable_microphone_pcm_offer() -> CapabilityOffer {
    let start = HostCallContractId::from(START_MICROPHONE_PCM_OPERATION);
    let pcm = kind_id(conduit_audio::AUDIO_PCM_INFO_ID);
    BackOfferBuilder::new(
        conduit_semantic_catalog::stoppable_microphone_pcm_semantic_contract(),
        Back {
            capability_id: "audio-capture-alsa-plug-microphone-pcm-until-stop".into(),
            execution_profile_id: "std/alsa-plug-microphone-pcm-s16le-16000-mono-p640@1".into(),
            implementation_id: STOPPABLE_MICROPHONE_PCM_IMPLEMENTATION.into(),
            artifact_id: "conduit-std-host/alsa-plug-microphone-pcm@3".into(),
            host_calls: vec![
                HostCallRequirement {
                    contract_id: HostCallContractId::from(MICROPHONE_PCM_OPERATION),
                    target_kind: Some(pcm.clone()),
                    maximum_in_flight: 1,
                    maximum_input_bytes: 1,
                    maximum_output_bytes: MICROPHONE_PCM_BLOCK_BYTES,
                },
                HostCallRequirement {
                    contract_id: start.clone(),
                    target_kind: Some(pcm.clone()),
                    maximum_in_flight: 1,
                    maximum_input_bytes: 0,
                    maximum_output_bytes: MICROPHONE_PCM_BLOCK_BYTES,
                },
            ],
            resource_requirements: vec![resource_requirement(MICROPHONE_CAPTURE_RESOURCE_CLASS, 1)],
            authority_requirements: vec![AuthorityRequirement {
                contract_id: AuthorityContractId::from(MICROPHONE_CAPTURE_AUTHORITY),
                host_call_contract_id: start,
                subject_kind: pcm,
            }],
        },
    )
    .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offer_keeps_endpoint_resource_and_capture_authority_explicit() {
        let offer = microphone_clip_offer();
        assert_eq!(offer.inputs.len(), 1);
        assert_eq!(offer.outputs.len(), 1);
        assert_eq!(offer.host_calls.len(), 1);
        assert_eq!(offer.resource_requirements.len(), 1);
        assert_eq!(offer.authority_requirements.len(), 1);
        assert_eq!(
            offer.host_calls[0].maximum_output_bytes,
            conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32
        );
    }

    #[test]
    fn finite_pcm_offer_has_one_scoped_device_and_exact_flow_block_limit() {
        let exact = finite_microphone_pcm_offer();
        let converted = converted_finite_microphone_pcm_offer();
        assert_ne!(exact.implementation, converted.implementation);
        assert_eq!(
            exact.resource_requirements,
            microphone_clip_offer().resource_requirements
        );
        assert_eq!(exact.resource_requirements, converted.resource_requirements);
        assert_eq!(
            exact.authority_requirements,
            converted.authority_requirements
        );
        let [pull] = exact.host_calls.as_slice() else {
            panic!("expected one bounded pull operation");
        };
        assert_eq!(pull.contract_id.as_str(), FINITE_MICROPHONE_PCM_OPERATION);
        assert_eq!(
            pull.target_kind.as_ref().unwrap().as_str(),
            conduit_audio::AUDIO_PCM_INFO_ID
        );
        assert_eq!(pull.maximum_output_bytes, FINITE_MICROPHONE_PCM_BLOCK_BYTES);
        assert_eq!(exact.outputs[0].port_id.as_str(), "pcm");
        assert_eq!(
            exact.outputs[0].temporal,
            conduit_core::PortTemporal::Flow { closes: true }
        );
    }
}
