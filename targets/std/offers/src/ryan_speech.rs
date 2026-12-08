//! Exact hosted Ryan speech realization with externally admitted voice custody.
use conduit_core::{
    kind_id, resource_requirement, ArtifactId, AuthorityContractId, AuthorityRequirement, Back,
    BackOfferBuilder, CapabilityId, CapabilityOffer, ExecutionProfileId, ImplementationId,
    ResourceContentRequirement,
};
use conduit_language::{LanguageCoverage, LanguageId};
use conduit_plot::rust_binding::BoundedSequence;

pub const RYAN_STREAM_IMPLEMENTATION: &str = "std/ryan-onnx-medium-stream@1";
pub const RYAN_STREAM_PROFILE: &str = "std/ryan-ort-1.23.2-s16le-22050-mono-p100@2";
pub const RYAN_STREAM_ARTIFACT: &str = "conduit-std-host/ryan-onnx-medium-stream@1";
pub const RYAN_STREAM_OPERATION: &str = "conduit.host/ryan-onnx-stream-next@2";
pub const RYAN_RESOURCE_CLASS: &str = "conduit.resource/ryan-onnx-provider@1";
pub const RYAN_CONTENT_PROFILE: &str = "std/ryan-onnx-provider-closure@1";
pub const RYAN_MAXIMUM_SEGMENTS: u32 = 32;
pub const RYAN_PCM_BLOCK_BYTES: u32 = crate::AUDIO_CONVERT_PCM_MAXIMUM_INPUT_BYTES;

pub fn ryan_streaming_offer(provider: ResourceContentRequirement) -> CapabilityOffer {
    let mut call = crate::espeak_streaming_host_call();
    call.contract_id = RYAN_STREAM_OPERATION.into();
    call.maximum_output_bytes = RYAN_PCM_BLOCK_BYTES;
    let mut resource = resource_requirement(RYAN_RESOURCE_CLASS, 1);
    resource.content = Some(provider);
    let authority = AuthorityRequirement {
        contract_id: AuthorityContractId::from(crate::ESPEAK_EXECUTE_AUTHORITY),
        host_call_contract_id: call.contract_id.clone(),
        subject_kind: kind_id(conduit_audio::AUDIO_PCM_INFO_ID),
    };
    let mut offer = BackOfferBuilder::new(
        conduit_tongues::streaming_synthesize_semantic_contract(),
        Back {
            capability_id: CapabilityId::from(RYAN_STREAM_IMPLEMENTATION),
            execution_profile_id: ExecutionProfileId::from(RYAN_STREAM_PROFILE),
            implementation_id: ImplementationId::from(RYAN_STREAM_IMPLEMENTATION),
            artifact_id: ArtifactId::from(RYAN_STREAM_ARTIFACT),
            host_calls: vec![call],
            resource_requirements: vec![resource],
            authority_requirements: vec![authority],
        },
    )
    .build();
    let coverage = LanguageCoverage::new(
        RYAN_STREAM_ARTIFACT.into(),
        BoundedSequence::try_from_iter([
            LanguageId::new("language/english".into()).expect("Ryan language")
        ])
        .expect("Ryan covers one language"),
        BoundedSequence::try_from_iter([]).expect("no selectable language mappings"),
        "std/ryan-medium-en-us@1".into(),
        BoundedSequence::try_from_iter([]).expect("no separately qualified varieties"),
        false,
    )
    .expect("finite Ryan language coverage");
    offer.realization_properties = vec![
        conduit_language::language_coverage_property(coverage).expect("Ryan language property")
    ];
    offer
}
