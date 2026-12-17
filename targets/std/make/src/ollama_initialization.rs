//! Checked intent for one installed Ollama generation provider.
use conduit_host_make::{
    BaseInitializationContract, ConfigurationValue, ImplementationMetadata, ImplementationOffer,
    KindConfigurationField, KindConfigurationRule, PrerequisiteNode,
};

use conduit_std_offers::{OLLAMA_BASE_KIND, OLLAMA_PROVIDER_IMPLEMENTATION};

pub(super) fn offer() -> ImplementationOffer {
    ImplementationOffer {
        base_kind: OLLAMA_BASE_KIND.into(),
        implementation_id: OLLAMA_PROVIDER_IMPLEMENTATION.into(),
        implementation_revision: 1,
        target_patterns: vec![crate::HOSTED_TARGET_ID.into()],
        prerequisites: Vec::new(),
        build_feature: None,
    }
}

pub(super) fn catalog_entry() -> (String, BaseInitializationContract) {
    let text = |key: &str, maximum| KindConfigurationField {
        key: key.into(),
        default_value: ConfigurationValue::Text(String::new()),
        rule: KindConfigurationRule::DataLabel { maximum },
    };
    (
        OLLAMA_PROVIDER_IMPLEMENTATION.into(),
        BaseInitializationContract {
            fields: vec![
                text("endpoint", 2048),
                text(
                    "model",
                    conduit_std_offers::MAXIMUM_LOCAL_MODEL_IDENTITY_BYTES as u32,
                ),
                text("offer_sha256", 64),
                KindConfigurationField {
                    key: "model_memory_mib".into(),
                    default_value: ConfigurationValue::U64(1),
                    rule: KindConfigurationRule::U64Range {
                        minimum: 1,
                        maximum: 131_072,
                    },
                },
            ],
        },
    )
}

pub(super) fn operation_metadata() -> (String, ImplementationMetadata) {
    let kind = conduit_std_offers::llm_contract(conduit_std_offers::LLM_GENERATE_REPLY_EVENTS_KIND)
        .expect("installed reply-events Kind")
        .into_capability_contract();
    let mut prerequisites = vec![
        PrerequisiteNode::Base(OLLAMA_BASE_KIND.into()),
        PrerequisiteNode::HostCall(conduit_std_offers::LOCAL_MODEL_OPERATION.into()),
    ];
    prerequisites.extend(
        [
            conduit_std_offers::LOCAL_MODEL_MEMORY_RESOURCE,
            conduit_std_offers::LOCAL_MODEL_COMPUTE_RESOURCE,
            conduit_std_offers::LOCAL_MODEL_INFERENCE_SLOT_RESOURCE,
            conduit_std_offers::LOCAL_MODEL_QUEUE_ITEM_RESOURCE,
            conduit_std_offers::LOCAL_MODEL_QUEUE_KIB_RESOURCE,
        ]
        .map(|class| PrerequisiteNode::Resource(class.into())),
    );
    (
        conduit_std_offers::LOCAL_MODEL_REPLY_EVENTS_IMPLEMENTATION.into(),
        ImplementationMetadata {
            kind: kind.kind_id.as_str().into(),
            contract_revision: kind.kind_contract_revision.as_str().into(),
            targets: vec![crate::HOSTED_TARGET_ID.into()],
            prerequisites,
        },
    )
}
