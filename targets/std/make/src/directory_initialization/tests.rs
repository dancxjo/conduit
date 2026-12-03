use super::*;
use conduit_host_make::BaseInitialization;
use std::collections::BTreeMap;

fn input(fields: &[(&str, &str)]) -> BaseInitialization {
    BaseInitialization {
        values: fields
            .iter()
            .map(|(key, value)| ((*key).into(), serde_json::Value::String((*value).into())))
            .collect(),
    }
}

#[test]
fn directory_contracts_require_exact_finite_fields() {
    let state = state_contract();
    let json = json_contract();
    for (contract, valid) in [
        (
            state,
            input(&[
                ("directory", "/selected/state"),
                ("preparation-pool", "fixture/state-preparation"),
            ]),
        ),
        (
            json,
            input(&[
                ("directory", "/selected/json"),
                ("preparation-pool", "fixture/json-preparation"),
                ("reference", "00"),
                ("operation", "read"),
                ("admission", "operator-admitted"),
            ]),
        ),
    ] {
        contract.validate().unwrap();
        assert!(valid.checked_values(&contract).is_ok());
        for key in valid.values.keys() {
            let mut missing = valid.clone();
            missing.values.remove(key);
            assert!(missing.checked_values(&contract).is_err(), "required {key}");
            let mut invalid = valid.clone();
            invalid.values.insert(key.clone(), serde_json::Value::Null);
            assert!(invalid.checked_values(&contract).is_err(), "typed {key}");
        }
        for label in [String::new(), "a".repeat(129), "invalid\nlabel".into()] {
            let mut invalid = valid.clone();
            invalid
                .values
                .insert("preparation-pool".into(), serde_json::Value::String(label));
            assert!(invalid.checked_values(&contract).is_err());
        }
        let mut invalid = valid.clone();
        invalid.values.insert(
            "directory".into(),
            serde_json::Value::String("a".repeat(1025)),
        );
        assert!(invalid.checked_values(&contract).is_err());
        let mut unknown = valid.clone();
        unknown
            .values
            .insert("implicit".into(), serde_json::Value::String("yes".into()));
        assert!(unknown.checked_values(&contract).is_err());
        if valid.values.contains_key("operation") {
            for operation in ["read", "publish"] {
                let mut valid = valid.clone();
                valid.values.insert(
                    "operation".into(),
                    serde_json::Value::String(operation.into()),
                );
                assert!(valid.checked_values(&contract).is_ok());
            }
            for (key, value) in [("operation", "erase"), ("admission", "ambient")] {
                let mut invalid = valid.clone();
                invalid
                    .values
                    .insert(key.into(), serde_json::Value::String(value.into()));
                assert!(invalid.checked_values(&contract).is_err());
            }
            let mut invalid = valid.clone();
            invalid.values.insert(
                "reference".into(),
                serde_json::Value::String("a".repeat(1025)),
            );
            assert!(invalid.checked_values(&contract).is_err());
        }
    }
}

#[test]
fn directory_drivers_are_explicit_linux_custody_only() {
    let state = state_offer();
    let json = json_offer();
    assert_eq!(
        state.base_kind,
        conduit_std_offers::BODY_STATE_DIRECTORY_BASE
    );
    assert_eq!(json.base_kind, conduit_std_offers::JSON_SNAPSHOT_BASE);
    assert_eq!(
        json.implementation_id,
        conduit_std_offers::JSON_SNAPSHOT_DIRECTORY_DRIVER
    );
    for offer in [state, json] {
        assert_eq!(
            offer.target_patterns,
            vec![
                crate::HOSTED_TARGET_ID.to_string(),
                "std/aarch64/raspberry-pi-3-model-b-plus-rev-1.3".into()
            ]
        );
        assert!(offer.prerequisites.is_empty());
        assert!(offer.build_feature.is_none());
    }
    let _: BTreeMap<String, ConfigurationValue> = input(&[
        ("directory", "/selected/state"),
        ("preparation-pool", "fixture/state-preparation"),
    ])
    .checked_values(&state_contract())
    .unwrap();
}
