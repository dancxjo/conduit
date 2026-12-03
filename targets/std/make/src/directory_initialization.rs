//! Explicit Linux directory intent. Checking this schema opens no directory and
//! grants no access. Runtime admission also requires absolute paths, an exact
//! canonical JSON snapshot reference, and correspondence to the actual resolved JSON Base identity.
use conduit_host_make::{
    BaseInitializationContract, ConfigurationValue, ImplementationOffer, KindConfigurationField,
    KindConfigurationRule,
};

fn field(key: &str, rule: KindConfigurationRule) -> KindConfigurationField {
    KindConfigurationField {
        key: key.into(),
        // Initialization fields are required by BaseInitialization::checked_values;
        // this structural value is never an ambient equipment selection.
        default_value: ConfigurationValue::Text(String::new()),
        rule,
    }
}

pub(super) fn state_contract() -> BaseInitializationContract {
    BaseInitializationContract {
        fields: vec![
            field(
                "directory",
                KindConfigurationRule::TextBytes { maximum: 1024 },
            ),
            field(
                "preparation-pool",
                KindConfigurationRule::DataLabel { maximum: 128 },
            ),
        ],
    }
}

pub(super) fn json_contract() -> BaseInitializationContract {
    BaseInitializationContract {
        fields: vec![
            field(
                "preparation-pool",
                KindConfigurationRule::DataLabel { maximum: 128 },
            ),
            field(
                "directory",
                KindConfigurationRule::TextBytes { maximum: 1024 },
            ),
            field(
                "reference",
                KindConfigurationRule::TextBytes { maximum: 1024 },
            ),
            field(
                "operation",
                KindConfigurationRule::TextOneOf {
                    values: vec!["read".into(), "publish".into()],
                },
            ),
            field(
                "admission",
                KindConfigurationRule::TextOneOf {
                    values: vec!["operator-admitted".into()],
                },
            ),
        ],
    }
}

fn offer(base: &str, driver: &str) -> ImplementationOffer {
    ImplementationOffer {
        base_kind: base.into(),
        implementation_id: driver.into(),
        implementation_revision: 1,
        // The directory providers are Linux-only; no Windows/macOS claim.
        target_patterns: vec![
            crate::HOSTED_TARGET_ID.into(),
            "std/aarch64/raspberry-pi-3-model-b-plus-rev-1.3".into(),
        ],
        prerequisites: vec![],
        build_feature: None,
    }
}

pub(super) fn state_offer() -> ImplementationOffer {
    offer(
        conduit_std_offers::BODY_STATE_DIRECTORY_BASE,
        conduit_std_offers::BODY_STATE_DIRECTORY_DRIVER,
    )
}

pub(super) fn json_offer() -> ImplementationOffer {
    offer(
        conduit_std_offers::JSON_SNAPSHOT_BASE,
        conduit_std_offers::JSON_SNAPSHOT_DIRECTORY_DRIVER,
    )
}

#[cfg(test)]
mod tests;
