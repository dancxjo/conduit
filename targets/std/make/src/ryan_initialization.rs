//! Make declarations for the selected Ryan reply synthesis Back.
use conduit_host_make::{
    BaseInitializationContract, ConfigurationValue, ImplementationMetadata, ImplementationOffer,
    KindConfigurationField, KindConfigurationRule, PackageCatalogContribution, PrerequisiteNode,
};
use conduit_std_offers::{
    RYAN_PROVIDER_RESOURCE_CLASS, RYAN_REPLY_STREAM_IMPLEMENTATION, RYAN_REPLY_STREAM_OPERATION,
    RYAN_SYNTHESIZER_BASE_KIND,
};

fn targets() -> Vec<String> {
    vec![
        "std/x86_64/computer".into(),
        "std/aarch64/raspberry-pi-5-model-b-rev-1.1-8gb".into(),
    ]
}

pub(super) fn offer() -> ImplementationOffer {
    ImplementationOffer {
        base_kind: RYAN_SYNTHESIZER_BASE_KIND.into(),
        implementation_id: RYAN_REPLY_STREAM_IMPLEMENTATION.into(),
        implementation_revision: 1,
        target_patterns: targets(),
        prerequisites: Vec::new(),
        build_feature: None,
    }
}

pub(super) fn with_ryan(mut catalog: PackageCatalogContribution) -> PackageCatalogContribution {
    let text = |key: &str, maximum| KindConfigurationField {
        key: key.into(),
        default_value: ConfigurationValue::Text(String::new()),
        rule: KindConfigurationRule::DataLabel { maximum },
    };
    catalog.initialization_contracts.insert(
        RYAN_REPLY_STREAM_IMPLEMENTATION.into(),
        BaseInitializationContract {
            fields: vec![
                text("python", 4096),
                text("runtime", 4096),
                text("provider_sha256", 64),
            ],
        },
    );
    let base = PrerequisiteNode::Base(RYAN_SYNTHESIZER_BASE_KIND.into());
    let resource = PrerequisiteNode::Resource(RYAN_PROVIDER_RESOURCE_CLASS.into());
    catalog.implementations.insert(
        RYAN_REPLY_STREAM_IMPLEMENTATION.into(),
        ImplementationMetadata {
            kind: "speech/synthesize-reply-events".into(),
            contract_revision: "conduit.speech/synthesize-reply-events@2".into(),
            targets: targets(),
            prerequisites: vec![
                base.clone(),
                PrerequisiteNode::HostCall(RYAN_REPLY_STREAM_OPERATION.into()),
                resource.clone(),
            ],
        },
    );
    catalog.dependencies.insert(resource, vec![base]);
    catalog
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_host_make::{
        check_host_configuration, parse_host_configuration_conduit, CheckedHostConfiguration,
        ConfigurationDiagnostic, MakeCatalog, MakePackageSet,
    };

    fn checked(source: &str) -> Result<CheckedHostConfiguration, Vec<ConfigurationDiagnostic>> {
        let packages = MakePackageSet::compose(&[&crate::HostedMakePackage]).unwrap();
        check_host_configuration(
            parse_host_configuration_conduit(source).unwrap(),
            &MakeCatalog::canonical().with_packages(&packages),
            &packages,
        )
    }

    #[test]
    fn checked_ryan_requires_its_runtime_closure_and_selects_the_reply_back() {
        let source = include_str!("../../profiles/linux-computer.host.conduit").replace(
            "  limits =",
            r#"  base = {kind: "speech/synthesizer", implementation: "std/ryan-onnx-reply-stream@1", initialization: {python: "/fixture/python", runtime: "/fixture/piper", provider_sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}}
  capability = {kind: "speech/synthesize-reply-events", pinned_implementation: "std/ryan-onnx-reply-stream@1"}
  need = {id: "std/ryan-onnx/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", class: "conduit.resource/ryan-onnx-provider@1", slots: 1, bytes: 1048576}
  limits ="#,
        );
        let accepted = checked(&source).unwrap();
        assert!(accepted.profile().capabilities.iter().any(|capability| {
            capability.kind == "speech/synthesize-reply-events"
                && capability.implementation == RYAN_REPLY_STREAM_IMPLEMENTATION
        }));
        let missing_model = source.replace(r#"runtime: "/fixture/piper", "#, "");
        assert!(checked(&missing_model).is_err());
    }
}
