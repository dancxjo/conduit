//! Checked artifact and provider-pool selection for a Linux Ryan Host.
use conduit_host_make::{
    BaseInitializationContract, CheckedHostConfiguration, ConfigurationValue, HostImage,
    ImplementationOffer, KindConfigurationField, KindConfigurationRule, MakeCatalog,
};
use std::path::PathBuf;

pub const RYAN_BASE_KIND: &str = "speech/synthesizer";
pub const RYAN_PROVIDER_IMPLEMENTATION: &str = "std/ryan-native-provider@1";
pub const FUNDED_RYAN_PROVIDER_IMPLEMENTATION: &str = "std/ryan-native-provider@2";
pub const RYAN_DEFAULT_PRIVATE_BYTES: u64 = 256 * 1024 * 1024;
pub const RYAN_MAXIMUM_PRIVATE_BYTES: u64 = 352 * 1024 * 1024;
pub const RYAN_PROVIDER_POOL: &str = "pool/ryan-native-voice";
pub const RYAN_CONTENT_BYTES: u64 = 128 * 1024 * 1024;

const ARTIFACT_FIELDS: [&str; 4] = ["worker", "pronunciation_library", "config", "checkpoint"];

fn contract() -> BaseInitializationContract {
    let text = |key: &str, maximum| KindConfigurationField {
        key: key.into(),
        default_value: ConfigurationValue::Text(String::new()),
        rule: KindConfigurationRule::DataLabel { maximum },
    };
    BaseInitializationContract {
        fields: ARTIFACT_FIELDS
            .iter()
            .copied()
            .chain(["runtime_library"])
            .map(|key| text(key, 4096))
            .chain([
                text("content_sha256", 64),
                KindConfigurationField {
                    key: "maximum_calls".into(),
                    default_value: ConfigurationValue::U64(1),
                    rule: KindConfigurationRule::U64Range {
                        minimum: 1,
                        maximum: u64::from(conduit_std_offers::RYAN_MAXIMUM_SEGMENTS),
                    },
                },
            ])
            .collect(),
    }
}

pub(super) fn catalog_entry() -> (String, BaseInitializationContract) {
    (RYAN_PROVIDER_IMPLEMENTATION.into(), contract())
}

pub(super) fn funded_catalog_entry() -> (String, BaseInitializationContract) {
    (FUNDED_RYAN_PROVIDER_IMPLEMENTATION.into(), funded_contract())
}

fn funded_contract() -> BaseInitializationContract {
    let mut contract = contract();
    contract.fields.push(KindConfigurationField {
        key: "private_backing_bytes".into(),
        default_value: ConfigurationValue::U64(RYAN_DEFAULT_PRIVATE_BYTES),
        rule: KindConfigurationRule::U64Range {
            minimum: RYAN_DEFAULT_PRIVATE_BYTES,
            maximum: RYAN_MAXIMUM_PRIVATE_BYTES,
        },
    });
    contract
}

pub(super) fn funded_offer() -> ImplementationOffer {
    let mut offer = offer();
    offer.implementation_id = FUNDED_RYAN_PROVIDER_IMPLEMENTATION.into();
    offer.implementation_revision = 2;
    offer
}

pub(super) fn offer() -> ImplementationOffer {
    ImplementationOffer {
        base_kind: RYAN_BASE_KIND.into(),
        implementation_id: RYAN_PROVIDER_IMPLEMENTATION.into(),
        implementation_revision: 1,
        target_patterns: vec![crate::HOSTED_TARGET_ID.into()],
        prerequisites: Vec::new(),
        build_feature: Some("native-model-backing".into()),
    }
}

pub(super) fn operation_metadata() -> [(String, conduit_host_make::ImplementationMetadata); 5] {
    use conduit_host_make::{ImplementationMetadata, PrerequisiteNode};
    use conduit_std_offers::*;
    let voice_metadata = |implementation: &str, voice: conduit_core::Kind, operation: &str| {
        (
            implementation.into(),
            ImplementationMetadata {
                kind: voice.kind_id.as_str().into(),
                contract_revision: voice.kind_contract_revision.as_str().into(),
                targets: vec![crate::HOSTED_TARGET_ID.into()],
                prerequisites: vec![
                    PrerequisiteNode::Base(RYAN_BASE_KIND.into()),
                    PrerequisiteNode::Resource(RYAN_RESOURCE_CLASS.into()),
                    PrerequisiteNode::HostCall(operation.into()),
                ],
            },
        )
    };
    let commit_metadata = |commit: conduit_core::CapabilityOffer| {
        (
            commit.implementation.implementation_id.as_str().into(),
            ImplementationMetadata {
                kind: commit.kind_id.as_str().into(),
                contract_revision: commit.kind_contract_revision.as_str().into(),
                targets: vec![crate::HOSTED_TARGET_ID.into()],
                prerequisites: commit
                    .host_calls
                    .iter()
                    .map(|call| PrerequisiteNode::HostCall(call.contract_id.as_str().into()))
                    .collect(),
            },
        )
    };
    [
        voice_metadata(
            RYAN_STREAM_IMPLEMENTATION,
            ryan_streaming_kind(),
            RYAN_STREAM_OPERATION,
        ),
        voice_metadata(
            RYAN_REPLY_STREAM_IMPLEMENTATION,
            ryan_reply_streaming_kind(),
            RYAN_REPLY_STREAM_OPERATION,
        ),
        commit_metadata(generated_reply_commit_offer()),
        commit_metadata(generated_reply_events_commit_offer()),
        commit_metadata(generated_streaming_replies_commit_offer()),
    ]
}

#[derive(Debug, PartialEq, Eq)]
pub struct CheckedRyanInitialization {
    pub worker: PathBuf,
    pub pronunciation_library: PathBuf,
    pub config: PathBuf,
    pub checkpoint: PathBuf,
    pub runtime_library: String,
    pub content_sha256: String,
    pub maximum_calls: u16,
    pub private_backing_bytes: u64,
    pub implementation: String,
}

impl CheckedRyanInitialization {
    pub fn from_image(
        checked: &CheckedHostConfiguration,
        image: &HostImage,
        catalog: &MakeCatalog,
    ) -> Result<Option<Self>, String> {
        conduit_host_make::verify_configuration_image(checked, image, catalog)?;
        Self::from_configuration(checked)
    }

    pub fn from_configuration(checked: &CheckedHostConfiguration) -> Result<Option<Self>, String> {
        let configuration = checked.configuration();
        let mut bases = configuration
            .bases
            .iter()
            .filter(|base| base.kind == RYAN_BASE_KIND);
        let Some(base) = bases.next() else {
            return Ok(None);
        };
        if bases.next().is_some()
            || configuration.target.os.as_deref() != Some("linux")
            || configuration.target.architecture != "x86_64"
            || !checked.resolved_bases().iter().any(|(kind, driver)| {
                kind == RYAN_BASE_KIND && matches!(driver.as_str(), RYAN_PROVIDER_IMPLEMENTATION | FUNDED_RYAN_PROVIDER_IMPLEMENTATION)
            })
        {
            return Err("Ryan requires one exact x86_64 Linux provider Base".into());
        }
        let implementation = checked.resolved_bases().iter()
            .find(|(kind, _)| kind == RYAN_BASE_KIND)
            .map(|(_, driver)| driver.as_str())
            .ok_or("Ryan Base has no selected implementation")?;
        let initialization_contract = if implementation == FUNDED_RYAN_PROVIDER_IMPLEMENTATION {
            funded_contract()
        } else {
            contract()
        };
        let values = base
            .initialization
            .as_ref()
            .ok_or("Ryan requires checked artifact initialization")?
            .checked_values(&initialization_contract)?;
        let text = |key| match values.get(key) {
            Some(ConfigurationValue::Text(value)) => Ok(value.as_str()),
            _ => Err(format!("Ryan initialization is missing {key}")),
        };
        let path = |key| {
            let value = text(key)?;
            if !std::path::Path::new(value).is_absolute() || value.as_bytes().contains(&0) {
                return Err(format!(
                    "Ryan artifact {key} requires an absolute Linux path"
                ));
            }
            Ok(PathBuf::from(value))
        };
        let content_sha256 = text("content_sha256")?;
        if content_sha256.len() != 64
            || !content_sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err("Ryan initialization requires an exact SHA-256 content identity".into());
        }
        let maximum_calls = match values.get("maximum_calls") {
            Some(ConfigurationValue::U64(value)) => {
                u16::try_from(*value).map_err(|e| e.to_string())?
            }
            _ => return Err("Ryan initialization is missing maximum_calls".into()),
        };
        let mut pools = configuration.resources.iter().filter(|pool| {
            pool.id == RYAN_PROVIDER_POOL || pool.class == conduit_std_offers::RYAN_RESOURCE_CLASS
        });
        let pool = pools
            .next()
            .ok_or("Ryan requires its exact provider resource pool")?;
        if pools.next().is_some()
            || pool.id != RYAN_PROVIDER_POOL
            || pool.class != conduit_std_offers::RYAN_RESOURCE_CLASS
            || pool.slots != 1
            || pool.bytes != RYAN_CONTENT_BYTES
        {
            return Err(
                "Ryan requires one exact immutable voice pool with a single provider slot".into(),
            );
        }
        path("runtime_library")?;
        Ok(Some(Self {
            worker: path("worker")?,
            pronunciation_library: path("pronunciation_library")?,
            config: path("config")?,
            checkpoint: path("checkpoint")?,
            runtime_library: text("runtime_library")?.into(),
            content_sha256: content_sha256.into(),
            maximum_calls,
            private_backing_bytes: match values.get("private_backing_bytes") {
                Some(ConfigurationValue::U64(bytes)) => *bytes,
                _ => RYAN_DEFAULT_PRIVATE_BYTES,
            },
            implementation: implementation.into(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_host_make::{
        canonical_host_configuration_conduit, check_host_configuration,
        parse_host_configuration_conduit, MakePackageSet,
    };

    fn checked(source: &str) -> Result<CheckedHostConfiguration, String> {
        let packages = MakePackageSet::compose(&[&crate::HostedMakePackage]).unwrap();
        check_host_configuration(
            parse_host_configuration_conduit(source).map_err(|e| format!("{e:?}"))?,
            &MakeCatalog::canonical().with_packages(&packages),
            &packages,
        )
        .map_err(|e| format!("{e:?}"))
    }

    #[test]
    fn checked_ryan_custody_requires_exact_artifacts_target_and_pool() {
        let original = include_str!("../../profiles/linux-computer.host.conduit");
        assert_eq!(
            CheckedRyanInitialization::from_configuration(&checked(original).unwrap()),
            Ok(None)
        );
        let source = original.replace("  limits =", r#"  base = {kind: "speech/synthesizer", implementation: "std/ryan-native-provider@1", initialization: {worker: "/voice/worker", pronunciation_library: "/voice/phonemes.so", config: "/voice/config.json", checkpoint: "/voice/voice.onnx", runtime_library: "/voice/runtime.so", content_sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", maximum_calls: 8}}
  need = {id: "pool/ryan-native-voice", class: "conduit.resource/ryan-onnx-provider@1", slots: 1, bytes: 134217728}
  limits ="#);
        let valid = checked(&source).unwrap();
        let ryan = CheckedRyanInitialization::from_configuration(&valid)
            .unwrap()
            .unwrap();
        assert_eq!(ryan.worker, PathBuf::from("/voice/worker"));
        assert_eq!(ryan.maximum_calls, 8);
        assert_eq!(ryan.private_backing_bytes, RYAN_DEFAULT_PRIVATE_BYTES);
        let funded_source = source
            .replace(RYAN_PROVIDER_IMPLEMENTATION, FUNDED_RYAN_PROVIDER_IMPLEMENTATION)
            .replace("maximum_calls: 8", "maximum_calls: 8, private_backing_bytes: 369098752");
        let funded = checked(&funded_source).unwrap();
        let selection = CheckedRyanInitialization::from_configuration(&funded)
            .unwrap()
            .unwrap();
        assert_eq!(selection.implementation, FUNDED_RYAN_PROVIDER_IMPLEMENTATION);
        assert_eq!(selection.private_backing_bytes, RYAN_MAXIMUM_PRIVATE_BYTES);
        assert_ne!(valid.configuration_id(), funded.configuration_id());
        assert!(checked(&funded_source.replace("369098752", "369098753")).is_err());
        assert!(checked(&funded_source.replace(", private_backing_bytes: 369098752", "")).is_err());

        let canonical = canonical_host_configuration_conduit(valid.configuration()).unwrap();
        assert_eq!(
            checked(&canonical).unwrap().configuration_id(),
            valid.configuration_id()
        );
        let packages = MakePackageSet::compose(&[&crate::HostedMakePackage]).unwrap();
        let catalog = MakeCatalog::canonical().with_packages(&packages);
        let (image, _) = conduit_host_make::build_default_host_image(
            valid.profile().clone(),
            &catalog,
            &packages,
            &conduit_host_make::BuildInputs {
                source_identity: "fixture/checked-ryan-source".into(),
                toolchain_available: true,
            },
        )
        .unwrap();
        assert_eq!(
            CheckedRyanInitialization::from_image(&valid, &image, &catalog),
            Ok(Some(ryan))
        );
        assert!(image.manifest.base_selections.iter().any(|base| {
            base.kind == RYAN_BASE_KIND && base.driver == RYAN_PROVIDER_IMPLEMENTATION
        }));
        let changed = checked(&source.replace("maximum_calls: 8", "maximum_calls: 9")).unwrap();
        assert!(CheckedRyanInitialization::from_image(&changed, &image, &catalog).is_err());
        for invalid in [
            source.replace("/voice/worker", "voice/worker"),
            source.replace("aaaaaa", "zzzzzz"),
            source.replace("maximum_calls: 8", "maximum_calls: 33"),
            source.replace("slots: 1", "slots: 2"),
            source.replace("134217728", "134217727"),
            source.replace(
                r#"machine: "computer", os: "linux""#,
                r#"machine: "windows-computer", os: "windows""#,
            ),
        ] {
            assert!(
                checked(&invalid)
                    .and_then(|checked| CheckedRyanInitialization::from_configuration(&checked))
                    .is_err(),
                "{invalid}"
            );
        }
    }
}
