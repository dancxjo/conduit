//! Typed draft settings and required data names, validated by the owning Kind.
use super::Refusal;
use conduit_core::{ConfigurationValue, KindConfigurationField, KindConfigurationRule};
use conduit_semantic_catalog::PaletteEntry;

pub(super) fn parse(
    field: &KindConfigurationField,
    text: &str,
) -> Result<ConfigurationValue, Refusal> {
    let value = match &field.default_value {
        ConfigurationValue::I64(_) => ConfigurationValue::I64(
            text.parse()
                .map_err(|_| Refusal::new("InvalidSetting", "Expected an integer"))?,
        ),
        ConfigurationValue::U64(_) => ConfigurationValue::U64(
            text.parse()
                .map_err(|_| Refusal::new("InvalidSetting", "Expected an unsigned integer"))?,
        ),
        ConfigurationValue::Text(_) => ConfigurationValue::Text(text.into()),
        ConfigurationValue::Unit(_) => ConfigurationValue::Unit(
            conduit_core::UnitConfigurationValue::parse(text)
                .map_err(|_| Refusal::new("InvalidSetting", "Expected a known unit"))?,
        ),
        _ => {
            return Err(Refusal::new(
                "UnsupportedSetting",
                "This setting has no draft editor",
            ))
        }
    };
    conduit_plot::validate_configuration_value(field, &value)
        .map_err(|error| Refusal::new("InvalidSetting", error.to_string()))?;
    Ok(value)
}

pub(super) fn display(value: &ConfigurationValue) -> Option<(String, &'static str)> {
    Some(match value {
        ConfigurationValue::I64(value) => (value.to_string(), "numeric"),
        ConfigurationValue::U64(value) => (value.to_string(), "numeric"),
        ConfigurationValue::Text(value) => (value.clone(), "text"),
        ConfigurationValue::Unit(value) => (value.source().into(), "text"),
        _ => return None,
    })
}

pub(super) fn data_label(
    entry: &PaletteEntry,
    label: Option<String>,
) -> Result<Option<ConfigurationValue>, Refusal> {
    let field = entry
        .configuration
        .iter()
        .find(|field| matches!(field.rule, KindConfigurationRule::DataLabel { .. }));
    match (field, label) {
        (Some(field), Some(label)) => {
            let value = ConfigurationValue::Text(label);
            let field = KindConfigurationField {
                key: field.key.clone(),
                default_value: field.default_value.clone(),
                rule: field.rule.clone(),
            };
            conduit_plot::validate_configuration_value(&field, &value)
                .map_err(|error| Refusal::new("InvalidSetting", error.to_string()))?;
            Ok(Some(value))
        }
        (Some(_), None) => Err(Refusal::new(
            "DataNameRequired",
            "Name the data before placing this Face Gear",
        )),
        (None, Some(_)) => Err(Refusal::new(
            "UnexpectedDataName",
            "This Gear has no data name",
        )),
        (None, None) => Ok(None),
    }
}
