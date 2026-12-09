//! Checked intent for one installed Ollama generation provider.
use conduit_host_make::{
    BaseInitializationContract, ConfigurationValue, ImplementationMetadata, ImplementationOffer,
    KindConfigurationField, KindConfigurationRule, PrerequisiteNode,
};

pub const OLLAMA_BASE_KIND: &str = "compute/ollama";
pub const OLLAMA_PROVIDER_IMPLEMENTATION: &str = "std/ollama-generation-provider@1";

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
                    conduit_ai::MAXIMUM_LOCAL_MODEL_IDENTITY_BYTES as u32,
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

pub(super) fn operation_metadata() -> [(String, ImplementationMetadata); 2] {
    [
        (
            conduit_ai::LLM_GENERATE_FLOW_KIND,
            conduit_ai::LOCAL_MODEL_IMPLEMENTATION,
        ),
        (
            conduit_ai::LLM_GENERATE_REPLY_EVENTS_KIND,
            conduit_ai::LOCAL_MODEL_REPLY_EVENTS_IMPLEMENTATION,
        ),
    ]
    .map(|(kind, implementation)| {
        let kind = conduit_ai::llm_contract(kind)
            .expect("installed generate-flow Kind")
            .into_capability_contract();
        let mut prerequisites = vec![
            PrerequisiteNode::Base(OLLAMA_BASE_KIND.into()),
            PrerequisiteNode::HostCall(conduit_ai::LOCAL_MODEL_OPERATION.into()),
        ];
        prerequisites.extend(
            [
                conduit_ai::LOCAL_MODEL_MEMORY_RESOURCE,
                conduit_ai::LOCAL_MODEL_COMPUTE_RESOURCE,
                conduit_ai::LOCAL_MODEL_INFERENCE_SLOT_RESOURCE,
                conduit_ai::LOCAL_MODEL_QUEUE_ITEM_RESOURCE,
                conduit_ai::LOCAL_MODEL_QUEUE_KIB_RESOURCE,
            ]
            .map(|class| PrerequisiteNode::Resource(class.into())),
        );
        (
            implementation.into(),
            ImplementationMetadata {
                kind: kind.kind_id.as_str().into(),
                contract_revision: kind.kind_contract_revision.as_str().into(),
                targets: vec![crate::HOSTED_TARGET_ID.into()],
                prerequisites,
            },
        )
    })
}
