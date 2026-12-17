//! Checked declarations for a streaming voice and its independent WAV writer.
use conduit_core::{
    ResourceAccessMode, ResourceContentRequirement, ResourceRetention, ResourceSharing,
};
use conduit_host_make::{
    BaseInitializationContract, ConfigurationValue, ImplementationMetadata, ImplementationOffer,
    KindConfigurationField, KindConfigurationRule, PackageCatalogContribution, PrerequisiteNode,
};
use conduit_std_offers::{
    audio_convert_pcm_profile_offer, audio_convert_pcm_reply_offer, ryan_reply_streaming_offer,
    ryan_streaming_offer, spoken_mask_offers, AUDIO_WAV_ARTIFACT_RESOURCE_CLASS,
    RYAN_PROVIDER_RESOURCE_CLASS, RYAN_STREAM_IMPLEMENTATION, SPEECH_SYNTHESIZER_BASE,
    SPOKEN_ARTIFACT_IMPLEMENTATION, WAV_ARTIFACT_BASE, WAV_ARTIFACT_DRIVER,
};

fn target_patterns() -> Vec<String> {
    vec![
        super::HOSTED_TARGET_ID.into(),
        "std/aarch64/raspberry-pi-5-model-b-rev-1.1-8gb".into(),
    ]
}

pub(super) fn drivers() -> impl Iterator<Item = ImplementationOffer> {
    [
        (SPEECH_SYNTHESIZER_BASE, RYAN_STREAM_IMPLEMENTATION),
        (WAV_ARTIFACT_BASE, WAV_ARTIFACT_DRIVER),
    ]
    .into_iter()
    .map(|(base, implementation)| ImplementationOffer {
        base_kind: base.into(),
        implementation_id: implementation.into(),
        implementation_revision: 1,
        target_patterns: target_patterns(),
        prerequisites: Vec::new(),
        build_feature: None,
    })
}

pub(super) fn with_voice(mut catalog: PackageCatalogContribution) -> PackageCatalogContribution {
    catalog.initialization_contracts.insert(
        RYAN_STREAM_IMPLEMENTATION.into(),
        BaseInitializationContract {
            fields: ["provider_sha256", "language_coverage_sha256"]
                .into_iter()
                .map(|key| KindConfigurationField {
                    key: key.into(),
                    default_value: ConfigurationValue::Text(String::new()),
                    rule: KindConfigurationRule::DataLabel { maximum: 64 },
                })
                .collect(),
        },
    );
    // Catalog metadata uses only the Back's kind, revision and prerequisites.
    // Runtime content requirements come from the initialized provider closure.
    let provider = ResourceContentRequirement {
        identity: conduit_core::ResourceSemanticIdentity::from_digest([1; 32]),
        version: conduit_core::ResourceVersionIdentity::from_digest([1; 32]),
        content_profile: "std/ryan-onnx-provider-closure@1".into(),
        maximum_bytes: 1,
        maximum_items: 1,
        retention: ResourceRetention::Boot,
        sharing: ResourceSharing::ImmutableReadMany,
        access: ResourceAccessMode::ReadPublished,
        generation_slots: 1,
        reader_leases: 1,
        publication_slots: 0,
        sensitive: false,
    };
    for offer in [
        ryan_streaming_offer(provider.clone()),
        ryan_reply_streaming_offer(provider),
        audio_convert_pcm_profile_offer(),
        audio_convert_pcm_reply_offer(),
    ]
    .into_iter()
    .chain(spoken_mask_offers().into_iter().filter(|offer| {
        offer.implementation.implementation_id.as_str() == SPOKEN_ARTIFACT_IMPLEMENTATION
    })) {
        catalog.implementations.insert(
            offer.implementation.implementation_id.as_str().into(),
            ImplementationMetadata {
                kind: offer.kind_id.as_str().into(),
                contract_revision: offer.kind_contract_revision.as_str().into(),
                targets: target_patterns(),
                prerequisites: offer
                    .host_calls
                    .iter()
                    .map(|call| PrerequisiteNode::HostCall(call.contract_id.as_str().into()))
                    .chain(offer.resource_requirements.iter().map(|resource| {
                        PrerequisiteNode::Resource(resource.class_id.as_str().into())
                    }))
                    .collect(),
            },
        );
    }
    for (resource, base) in [
        (RYAN_PROVIDER_RESOURCE_CLASS, SPEECH_SYNTHESIZER_BASE),
        (AUDIO_WAV_ARTIFACT_RESOURCE_CLASS, WAV_ARTIFACT_BASE),
    ] {
        catalog.dependencies.insert(
            PrerequisiteNode::Resource(resource.into()),
            vec![PrerequisiteNode::Base(base.into())],
        );
    }
    catalog
}
