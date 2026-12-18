//! Checked IMAGE declaration for an existing bounded Ollama streaming provider.
use conduit_host_make::{
    BaseInitializationContract, ConfigurationValue, ImplementationMetadata, ImplementationOffer,
    KindConfigurationField, KindConfigurationRule, PrerequisiteNode,
};
use conduit_std_offers::{
    local_model_stream_contract, LLM_STREAM_GENERATE_KIND, LOCAL_MODEL_COMPUTE_RESOURCE,
    LOCAL_MODEL_IMPLEMENTATION, LOCAL_MODEL_INFERENCE_SLOT_RESOURCE, LOCAL_MODEL_MEMORY_RESOURCE,
    LOCAL_MODEL_OPERATION, LOCAL_MODEL_QUEUE_ITEM_RESOURCE, LOCAL_MODEL_QUEUE_KIB_RESOURCE,
};

use conduit_std_offers::{LOCAL_MODEL_IMAGE_BASE as BASE, LOCAL_MODEL_IMAGE_DRIVER as DRIVER};
pub const RESOURCES: [&str; 5] = [
    LOCAL_MODEL_MEMORY_RESOURCE,
    LOCAL_MODEL_COMPUTE_RESOURCE,
    LOCAL_MODEL_INFERENCE_SLOT_RESOURCE,
    LOCAL_MODEL_QUEUE_ITEM_RESOURCE,
    LOCAL_MODEL_QUEUE_KIB_RESOURCE,
];

pub(super) fn contract() -> BaseInitializationContract {
    let text = |key: &str, maximum| KindConfigurationField {
        key: key.into(),
        default_value: ConfigurationValue::Text("".into()),
        rule: KindConfigurationRule::DataLabel { maximum },
    };
    BaseInitializationContract {
        fields: vec![
            text("endpoint", 2048),
            text("model", 256),
            text("model_digest", 71),
            KindConfigurationField {
                key: "admitted_memory_mib".into(),
                default_value: ConfigurationValue::U64(1),
                rule: KindConfigurationRule::U64Range {
                    minimum: 1,
                    maximum: 131_072,
                },
            },
        ],
    }
}

pub(super) fn offer() -> ImplementationOffer {
    ImplementationOffer {
        base_kind: BASE.into(),
        implementation_id: DRIVER.into(),
        implementation_revision: 1,
        target_patterns: vec![super::HOSTED_TARGET_ID.into()],
        prerequisites: Vec::new(),
        build_feature: None,
    }
}

pub(super) fn metadata() -> (String, ImplementationMetadata) {
    let mut prerequisites = vec![
        PrerequisiteNode::Base(BASE.into()),
        PrerequisiteNode::HostCall(LOCAL_MODEL_OPERATION.into()),
    ];
    prerequisites.extend(RESOURCES.map(|class| PrerequisiteNode::Resource(class.into())));
    (
        LOCAL_MODEL_IMPLEMENTATION.into(),
        ImplementationMetadata {
            kind: LLM_STREAM_GENERATE_KIND.into(),
            contract_revision: local_model_stream_contract()
                .kind_contract_revision
                .as_str()
                .into(),
            targets: vec![super::HOSTED_TARGET_ID.into()],
            prerequisites,
        },
    )
}

pub(super) fn base_dependency() -> (PrerequisiteNode, Vec<PrerequisiteNode>) {
    (
        PrerequisiteNode::Base(BASE.into()),
        vec![PrerequisiteNode::Driver(DRIVER.into())],
    )
}

#[cfg(test)]
mod tests;
