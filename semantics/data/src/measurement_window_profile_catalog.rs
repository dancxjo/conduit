//! Explicit authored construction of the existing typed retention policy.
//! No observation, acquisition, clock or Host authority is created here.
use crate::{
    measurement_window_profile_type, FullWindowPolicy, MeasurementRange, MeasurementWindowProfile,
    MAXIMUM_MEASUREMENT_CLOCK_BASIS_BYTES, MAXIMUM_MEASUREMENT_WINDOW_PROFILE_BYTES,
    MAXIMUM_MEASUREMENT_WINDOW_SAMPLES,
};
use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use conduit_core::{
    kind_id, port_id, CapabilityLimits, ConfigurationEntry, ConfigurationValue,
    FrontStartupParameter, Kind, KindConfigurationField, KindConfigurationRule, KindSemanticLaw,
    KindTerminalBehavior, PortDescriptor, PortDirection, PortTemporal, Quantity,
    QuantityConfigurationValue, StructuredInfoValue, Unit,
};
use conduit_plot::{KindSignature, ProfileCatalog, StartupCatalog, StartupParameterSignature};

pub const MEASUREMENT_WINDOW_PROFILE_KIND: &str = "data/measurement-window-profile";
pub const MEASUREMENT_WINDOW_PROFILE_REVISION: &str =
    "conduit.data/measurement-window-profile-source@1";
/// Exact finite payload plus the fixed canonical StructuredInfo leaf envelope.
pub fn measurement_window_profile_extent() -> u32 {
    let prefix = measurement_window_profile_type()
        .canonical_bytes()
        .expect("bounded profile schema")
        .len();
    (prefix + 5 + MAXIMUM_MEASUREMENT_WINDOW_PROFILE_BYTES) as u32
}

pub fn measurement_window_profile_semantic_contract() -> Kind {
    let quantity = |key: &str, coefficient| KindConfigurationField {
        key: key.into(),
        default_value: ConfigurationValue::Quantity(
            QuantityConfigurationValue::from_value(Quantity::new(coefficient, Unit::Percent))
                .expect("exact whole percent default"),
        ),
        rule: KindConfigurationRule::Quantity,
    };
    let configuration = vec![
        KindConfigurationField {
            key: "capacity".into(),
            default_value: ConfigurationValue::U64(8),
            rule: KindConfigurationRule::U64Range {
                minimum: 1,
                maximum: MAXIMUM_MEASUREMENT_WINDOW_SAMPLES as u64,
            },
        },
        quantity("minimum", 0),
        quantity("maximum", 100),
        KindConfigurationField {
            key: "clock-basis".into(),
            default_value: ConfigurationValue::Text("control-occurrence".into()),
            rule: KindConfigurationRule::TextBytes {
                maximum: MAXIMUM_MEASUREMENT_CLOCK_BASIS_BYTES,
            },
        },
        KindConfigurationField {
            key: "when-full".into(),
            default_value: ConfigurationValue::Text("reject".into()),
            rule: KindConfigurationRule::TextOneOf {
                values: vec!["reject".into(), "drop-oldest".into()],
            },
        },
    ];
    Kind {
        kind_id: kind_id(MEASUREMENT_WINDOW_PROFILE_KIND),
        kind_contract_revision: MEASUREMENT_WINDOW_PROFILE_REVISION.into(),
        startup_parameters: configuration
            .iter()
            .map(|field| FrontStartupParameter {
                name: field.key.clone(),
                value_type: field.default_value.semantic_kind(),
                has_default: true,
            })
            .collect(),
        shorthand: None,
        inputs: vec![],
        outputs: vec![PortDescriptor {
            port_id: port_id("profile"),
            value_kind: measurement_window_profile_type()
                .profile()
                .expect("bounded profile")
                .value_kind()
                .clone(),
            direction: PortDirection::Output,
            temporal: PortTemporal::Value,
            abnormal_kind: None,
        }],
        configuration,
        semantic_laws: vec![KindSemanticLaw::Terminal(KindTerminalBehavior::EmitsOnce)],
        limits: CapabilityLimits {
            max_active_instances: 8,
            max_queue_items: 1,
            max_queue_bytes: conduit_core::MAXIMUM_STRUCTURED_CANONICAL_BYTES as u32,
        },
    }
}

pub fn install_measurement_window_profile_catalog(
    startup: &mut StartupCatalog,
    profile: &mut ProfileCatalog,
) -> Result<(), String> {
    let kind = measurement_window_profile_semantic_contract();
    startup.insert(KindSignature {
        kind: MEASUREMENT_WINDOW_PROFILE_KIND.into(),
        startup_parameters: kind
            .configuration
            .iter()
            .map(|field| {
                let (value_type, default) = match &field.default_value {
                    ConfigurationValue::U64(value) => ("Count", value.to_string()),
                    ConfigurationValue::Quantity(value) => ("Quantity", value.source().to_string()),
                    ConfigurationValue::Text(value) => ("Text", format!("\"{value}\"")),
                    _ => unreachable!("measurement profile constructor fields"),
                };
                StartupParameterSignature {
                    name: field.key.clone(),
                    value_type: value_type.into(),
                    default: Some(default),
                }
            })
            .collect::<Vec<_>>(),
    })?;
    startup.insert_fore(MEASUREMENT_WINDOW_PROFILE_KIND, kind.checked_front())?;
    profile
        .insert_kind(kind)
        .map_err(|error| alloc::format!("{error:?}"))
}

/// Independently validate actual selected configuration against the owning
/// Kind before constructing and encoding the typed retention policy. Reject
/// unknown, missing and duplicate keys and incompatible units/roles/ranges.
pub fn measurement_window_profile_from_configuration(
    configuration: &[ConfigurationEntry],
) -> Result<MeasurementWindowProfile, String> {
    let contract = measurement_window_profile_semantic_contract();
    if configuration.len() != contract.configuration.len() {
        return Err("measurement profile configuration count differs".into());
    }
    for field in &contract.configuration {
        let mut entries = configuration.iter().filter(|entry| entry.key == field.key);
        let entry = entries
            .next()
            .ok_or("missing measurement profile configuration")?;
        if entries.next().is_some() {
            return Err("duplicate measurement profile configuration".into());
        }
        conduit_plot::validate_configuration_value(field, &entry.value)
            .map_err(|e| e.to_string())?;
    }
    let get = |key: &str| {
        configuration
            .iter()
            .find(|entry| entry.key == key)
            .map(|entry| &entry.value)
            .ok_or("missing measurement profile field")
    };
    let ConfigurationValue::U64(capacity) = get("capacity")? else {
        return Err("invalid profile capacity".into());
    };
    let ConfigurationValue::Quantity(minimum) = get("minimum")? else {
        return Err("invalid profile minimum".into());
    };
    let ConfigurationValue::Quantity(maximum) = get("maximum")? else {
        return Err("invalid profile maximum".into());
    };
    let ConfigurationValue::Text(clock_basis) = get("clock-basis")? else {
        return Err("invalid profile clock basis".into());
    };
    if clock_basis.trim().is_empty() || clock_basis.chars().any(char::is_control) {
        return Err("invalid profile clock basis".into());
    }
    let ConfigurationValue::Text(policy) = get("when-full")? else {
        return Err("invalid profile full policy".into());
    };
    let full_policy = match policy.as_str() {
        "reject" => FullWindowPolicy::Reject,
        "drop-oldest" => FullWindowPolicy::DropOldest,
        _ => return Err("invalid profile full policy".into()),
    };
    let result = MeasurementWindowProfile {
        capacity: u8::try_from(*capacity).map_err(|_| "invalid profile capacity")?,
        range: MeasurementRange {
            minimum: minimum.value(),
            maximum: maximum.value(),
        },
        clock_basis: clock_basis.clone(),
        full_policy,
    };
    result
        .validate()
        .map_err(|error| format!("invalid measurement window profile: {error:?}"))?;
    Ok(result)
}

pub fn measurement_window_profile_value(
    configuration: &[ConfigurationEntry],
) -> Result<StructuredInfoValue, String> {
    let profile = measurement_window_profile_from_configuration(configuration)?;
    let payload = crate::encode_measurement_window_profile(&profile)
        .map_err(|error| format!("encode measurement window profile: {error:?}"))?;
    StructuredInfoValue::leaf(measurement_window_profile_type(), payload)
        .map_err(|error| format!("measurement window profile envelope: {error:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn defaults() -> Vec<ConfigurationEntry> {
        measurement_window_profile_semantic_contract()
            .configuration
            .into_iter()
            .map(|field| ConfigurationEntry {
                key: field.key,
                value: field.default_value,
            })
            .collect()
    }
    fn replace(entries: &mut [ConfigurationEntry], key: &str, value: ConfigurationValue) {
        entries
            .iter_mut()
            .find(|entry| entry.key == key)
            .unwrap()
            .value = value;
    }
    #[test]
    fn checked_retention_profile_preserves_exact_quantities_and_policy() {
        let mut entries = defaults();
        replace(&mut entries, "capacity", ConfigurationValue::U64(2));
        replace(
            &mut entries,
            "minimum",
            ConfigurationValue::Quantity(
                QuantityConfigurationValue::from_value(Quantity::new(9, Unit::Celsius)).unwrap(),
            ),
        );
        replace(
            &mut entries,
            "maximum",
            ConfigurationValue::Quantity(
                QuantityConfigurationValue::from_value(Quantity::new(16, Unit::Celsius)).unwrap(),
            ),
        );
        replace(
            &mut entries,
            "when-full",
            ConfigurationValue::Text("drop-oldest".into()),
        );
        let profile = measurement_window_profile_from_configuration(&entries).unwrap();
        assert_eq!(profile.capacity, 2);
        assert_eq!(profile.full_policy, FullWindowPolicy::DropOldest);
        assert_eq!(profile.range.minimum, Quantity::new(9, Unit::Celsius));
        assert_eq!(profile.range.maximum, Quantity::new(16, Unit::Celsius));
        let canonical = measurement_window_profile_value(&entries)
            .unwrap()
            .canonical_bytes()
            .unwrap();
        assert!(canonical.len() <= measurement_window_profile_extent() as usize);
        conduit_core::PreparedStructuredValueValidator::new(
            &measurement_window_profile_type(),
            measurement_window_profile_extent() as usize,
        )
        .unwrap()
        .validate(&canonical)
        .unwrap();
        assert_eq!(
            crate::decode_measurement_window_profile(
                &crate::encode_measurement_window_profile(&profile).unwrap()
            )
            .unwrap(),
            profile
        );
        for (key, value) in [
            ("capacity", ConfigurationValue::U64(0)),
            ("capacity", ConfigurationValue::U64(65)),
            ("clock-basis", ConfigurationValue::Text("".into())),
            ("when-full", ConfigurationValue::Text("invent".into())),
            (
                "minimum",
                ConfigurationValue::Quantity(
                    QuantityConfigurationValue::from_value(Quantity::new(17, Unit::Celsius))
                        .unwrap(),
                ),
            ),
            (
                "minimum",
                ConfigurationValue::Quantity(
                    QuantityConfigurationValue::from_value(Quantity::new(5, Unit::Percent))
                        .unwrap(),
                ),
            ),
        ] {
            let mut refused = entries.clone();
            replace(&mut refused, key, value);
            assert!(measurement_window_profile_value(&refused).is_err(), "{key}");
        }
        let mut missing = entries.clone();
        missing.pop();
        assert!(measurement_window_profile_value(&missing).is_err());
        let mut duplicate = entries.clone();
        duplicate[0] = duplicate[1].clone();
        assert!(measurement_window_profile_value(&duplicate).is_err());
    }
    #[test]
    fn ordinary_checked_source_constructs_the_existing_profile_port() {
        let mut startup = StartupCatalog::new();
        let mut profile = ProfileCatalog::new();
        crate::install_measurement_window_catalog(&mut startup, &mut profile).unwrap();
        install_measurement_window_profile_catalog(&mut startup, &mut profile).unwrap();
        let source="plot history {\n policy: data/measurement-window-profile(capacity = 2, minimum = 0%, maximum = 100%, clock-basis = \"simulation\", when-full = \"reject\")\n window: data/measurement-count-window\n policy.profile >> window.profile\n}\n";
        let checked = conduit_plot::check_syntax_document(
            &conduit_plot::parse_syntax_document(source),
            &startup,
        )
        .unwrap();
        let expanded =
            conduit_plot::expand_canonical_plot_for_authoring(&checked, "history", &profile)
                .unwrap();
        let policy = expanded
            .expanded
            .gears
            .iter()
            .find(|gear| gear.kind_id.as_str() == MEASUREMENT_WINDOW_PROFILE_KIND)
            .unwrap();
        let result = measurement_window_profile_from_configuration(&policy.configuration).unwrap();
        assert_eq!(result.capacity, 2);
        assert_eq!(result.clock_basis, "simulation");
        assert_eq!(result.range.maximum, Quantity::new(100, Unit::Percent));
    }
}
