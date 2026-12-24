//! Canonical source spelling and exact palette admission shared by Patchbay editors.
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use conduit_core::{ConfigurationValue, KindConfigurationRule};
use conduit_plot::{ProfileCatalog, StartupCatalog};
use conduit_semantic_catalog::PaletteEntry;

pub use crate::{PatchbayGraph, PatchbayPortCompatibility};

pub fn accepts(entry: &PaletteEntry, startup: &StartupCatalog, profile: &ProfileCatalog) -> bool {
    let signature = startup.signature(entry.kind_id.as_str());
    signature.is_some()
        && profile.canonical_kind(&entry.kind_id).is_some_and(|kind| {
            kind.kind_contract_revision == entry.kind_contract_revision
                && kind.checked_front() == entry.front
                && kind.inputs == entry.inputs
                && kind.outputs == entry.outputs
                && kind.semantic_laws == entry.semantic_laws
                && kind.limits == entry.limits
                && kind.configuration.len() == entry.configuration.len()
                && kind
                    .configuration
                    .iter()
                    .zip(&entry.configuration)
                    .all(|(field, projected)| {
                        field.key == projected.key
                            && field.default_value == projected.default_value
                            && field.rule == projected.rule
                    })
        })
}

pub fn cord_statement(source: &str, sink: &str) -> String {
    format!("    {source} >> {sink}\n")
}

pub fn gear_statement(
    entry: &PaletteEntry,
    name: &str,
    label_value: Option<&ConfigurationValue>,
) -> String {
    let invocation = if entry.configuration.is_empty() {
        entry.kind_id.as_str().to_string()
    } else {
        let arguments = entry
            .configuration
            .iter()
            .map(|field| {
                configuration_spelling(
                    &field.rule,
                    if matches!(
                        field.rule,
                        conduit_core::KindConfigurationRule::DataLabel { .. }
                    ) {
                        label_value.expect("required data label validated")
                    } else {
                        &field.default_value
                    },
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        format!("{}({arguments})", entry.kind_id.as_str())
    };
    format!("    {name}: {invocation}\n")
}

pub fn canonical_gear_stem(kind: &str) -> Option<String> {
    let stem = kind.rsplit('/').next().unwrap_or(kind);
    if stem.is_empty()
        || !stem
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return None;
    }
    Some(stem.into())
}

pub fn configuration_spelling(rule: &KindConfigurationRule, value: &ConfigurationValue) -> String {
    match (rule, value) {
        (KindConfigurationRule::DurationMillis { .. }, ConfigurationValue::U64(value)) => {
            format!("{value}ms")
        }
        (_, ConfigurationValue::Bool(value)) => value.to_string(),
        (_, ConfigurationValue::U64(value)) => value.to_string(),
        (_, ConfigurationValue::I64(value)) => value.to_string(),
        (_, ConfigurationValue::Text(value)) => {
            format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
        }
        (_, ConfigurationValue::Structured(value)) => format!(
            "<structured:{}:{}-bytes>",
            value.profile().as_str(),
            value.canonical_value().len()
        ),
        (_, ConfigurationValue::Quantity(value)) => value.source().to_string(),
        (_, ConfigurationValue::Unit(value)) => value.source().to_string(),
        (_, ConfigurationValue::TemperatureDifference(value)) => value.source().to_string(),
    }
}

/// Replace only the argument of the invocation selected in this source revision.
pub fn replace_argument(
    source: &str,
    invocation: &conduit_plot::Invocation,
    index: usize,
    key: &str,
    spelling: &str,
) -> Option<String> {
    use conduit_plot::Argument;
    let mut candidate = source.to_string();
    let named = invocation.arguments.iter().find_map(|arg| match arg {
        Argument::Named { name, value, .. } if name.text == key => Some(value),
        _ => None,
    });
    let positional = match invocation.arguments.get(index) {
        Some(Argument::Positional(value)) => Some(value),
        _ => None,
    };
    if let Some(value) = named.or(positional) {
        let range = value.span.start..value.span.end;
        source.get(range.clone())?;
        candidate.replace_range(range, spelling);
    } else if invocation.arguments.is_empty() {
        source.get(..invocation.span.end)?;
        candidate.insert_str(invocation.span.end, &format!("({key} = {spelling})"));
    } else {
        let range = invocation.span.start..invocation.span.end;
        let close = invocation.span.start + source.get(range)?.rfind(')')?;
        candidate.insert_str(close, &format!(", {key} = {spelling}"));
    }
    Some(candidate)
}
