//! Declare the hosted streaming model Base without connecting to a provider.
use conduit_host_make::{
    BaseInitializationContract, ConfigurationValue, ImplementationMetadata, ImplementationOffer,
    KindConfigurationField, KindConfigurationRule, PackageCatalogContribution, PrerequisiteNode,
};
use conduit_std_offers::installed_model as model;

pub(super) fn offer() -> ImplementationOffer {
    ImplementationOffer {
        base_kind: model::BASE.into(),
        implementation_id: model::LOCAL_MODEL_IMPLEMENTATION.into(),
        implementation_revision: 1,
        target_patterns: vec!["std/x86_64/computer".into()],
        prerequisites: Vec::new(),
        build_feature: None,
    }
}

pub(super) fn contribute(catalog: &mut PackageCatalogContribution) {
    let base = PrerequisiteNode::Base(model::BASE.into());
    let resources = model::RESOURCE_CLASSES.map(|class| PrerequisiteNode::Resource(class.into()));
    let semantic = model::llm_contract(model::LLM_STREAM_GENERATE_TURNS_KIND)
        .expect("installed model profile is catalogued");
    let prerequisites = [
        base,
        PrerequisiteNode::HostCall(model::LOCAL_MODEL_OPERATION.into()),
    ]
    .into_iter()
    .chain(resources)
    .collect();
    catalog.implementations.insert(
        model::LOCAL_MODEL_IMPLEMENTATION.into(),
        ImplementationMetadata {
            kind: semantic.kind_id.as_str().into(),
            contract_revision: semantic.kind_contract_revision.as_str().into(),
            targets: offer().target_patterns,
            prerequisites,
        },
    );
    catalog.initialization_contracts.insert(
        model::LOCAL_MODEL_IMPLEMENTATION.into(),
        BaseInitializationContract {
            fields: vec![KindConfigurationField {
                key: model::MODEL_CONTENT_IDENTITY_FIELD.into(),
                default_value: ConfigurationValue::Text("".into()),
                rule: KindConfigurationRule::DataLabel {
                    maximum: model::MAXIMUM_LOCAL_MODEL_IDENTITY_BYTES as u32,
                },
            }],
        },
    );
}
