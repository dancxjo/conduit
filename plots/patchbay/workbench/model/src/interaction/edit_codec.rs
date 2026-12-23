//! Exact edit fields within the bounded interaction envelope.
use super::*;

pub(super) fn encode_edit(
    output: &mut Vec<u8>,
    edit: &PatchbayEdit,
) -> Result<(), InteractionError> {
    edit.validate()?;
    push_field(output, edit.operation())?;
    let basis = edit.basis();
    push_field(output, basis.source_document_id.as_str())?;
    output.extend_from_slice(&basis.source_revision.to_le_bytes());
    push_field(output, basis.expanded_plot_id.as_str())?;
    match edit {
        PatchbayEdit::PlaceGear {
            kind_id,
            data_label,
            ..
        } => {
            push_field(output, kind_id)?;
            // Unnamed non-Face placement retains its existing bounded encoding.
            // Named placement adds one explicit bounded Text field.
            if let Some(label) = data_label {
                output.push(1);
                push_field(output, label)?;
            }
            Ok(())
        }
        PatchbayEdit::DuplicateGear {
            subject_identity, ..
        }
        | PatchbayEdit::RemoveGear {
            subject_identity, ..
        }
        | PatchbayEdit::RemoveCord {
            subject_identity, ..
        } => push_field(output, subject_identity),
        PatchbayEdit::ConnectPorts {
            source_identity,
            sink_identity,
            ..
        } => {
            push_field(output, source_identity)?;
            push_field(output, sink_identity)
        }
        PatchbayEdit::RerouteCord {
            cord_identity,
            endpoint_identity,
            ..
        } => {
            push_field(output, cord_identity)?;
            push_field(output, endpoint_identity)
        }
        PatchbayEdit::KeepFrequency {
            sink_identity,
            frequency,
            ..
        } => {
            push_field(output, sink_identity)?;
            // The edit Plot also reconstructs this bounded physical literal.
            // Reject a catalog-dependent spelling that would change its meaning.
            let source = frequency.source();
            if conduit_core::QuantityConfigurationValue::parse(source).as_ref() != Ok(frequency) {
                return Err(InteractionError::MalformedValue);
            }
            push_field(output, source)
        }
        PatchbayEdit::ConfigureGear {
            subject_identity,
            key,
            value,
            ..
        } => {
            push_field(output, subject_identity)?;
            push_field(output, key)?;
            encode_configuration_value(output, value)
        }
    }
}

pub(super) fn decode_edit(
    input: &[u8],
    cursor: &mut usize,
) -> Result<PatchbayEdit, InteractionError> {
    let operation = read_field(input, cursor)?;
    let source_document_id = SourceDocumentId::from(read_field(input, cursor)?);
    let source_revision = read_u64(input, cursor)?;
    let expanded_plot_id = ExpandedPlotId::from(read_field(input, cursor)?);
    let basis = PatchbayEditBasis::new(source_document_id, source_revision, expanded_plot_id)?;
    match operation.as_str() {
        "place-gear" => Ok(PatchbayEdit::PlaceGear {
            basis,
            kind_id: read_field(input, cursor)?,
            data_label: if *cursor == input.len() {
                None
            } else {
                if input.get(*cursor) != Some(&1) {
                    return Err(InteractionError::MalformedValue);
                }
                *cursor += 1;
                Some(read_field(input, cursor)?)
            },
        }),
        "duplicate-gear" => Ok(PatchbayEdit::DuplicateGear {
            basis,
            subject_identity: read_field(input, cursor)?,
        }),
        "remove-gear" => Ok(PatchbayEdit::RemoveGear {
            basis,
            subject_identity: read_field(input, cursor)?,
        }),
        "remove-cord" => Ok(PatchbayEdit::RemoveCord {
            basis,
            subject_identity: read_field(input, cursor)?,
        }),
        "connect-ports" => Ok(PatchbayEdit::ConnectPorts {
            basis,
            source_identity: read_field(input, cursor)?,
            sink_identity: read_field(input, cursor)?,
        }),
        "reroute-cord" => Ok(PatchbayEdit::RerouteCord {
            basis,
            cord_identity: read_field(input, cursor)?,
            endpoint_identity: read_field(input, cursor)?,
        }),
        "keep-frequency" => {
            let sink_identity = read_field(input, cursor)?;
            let frequency =
                conduit_core::QuantityConfigurationValue::parse(&read_field(input, cursor)?)
                    .map_err(|_| InteractionError::MalformedValue)?;
            Ok(PatchbayEdit::KeepFrequency {
                basis,
                sink_identity,
                frequency,
            })
        }
        "configure-gear" => Ok(PatchbayEdit::ConfigureGear {
            basis,
            subject_identity: read_field(input, cursor)?,
            key: read_field(input, cursor)?,
            value: decode_configuration_value(input, cursor)?,
        }),
        _ => Err(InteractionError::MalformedValue),
    }
}

fn encode_configuration_value(
    output: &mut Vec<u8>,
    value: &ConfigurationValue,
) -> Result<(), InteractionError> {
    match value {
        ConfigurationValue::Bool(value) => {
            output.push(1);
            output.push(u8::from(*value));
        }
        ConfigurationValue::U64(value) => {
            output.push(2);
            output.extend_from_slice(&value.to_le_bytes());
        }
        ConfigurationValue::I64(value) => {
            output.push(3);
            output.extend_from_slice(&value.to_le_bytes());
        }
        ConfigurationValue::Text(value) => {
            output.push(4);
            push_field(output, value)?;
        }
        ConfigurationValue::Structured(value) => {
            output.push(5);
            push_field(output, value.profile().as_str())?;
            push_blob(output, value.canonical_value())?;
        }
        ConfigurationValue::Quantity(value) => {
            output.push(6);
            push_blob(output, value.canonical_value())?;
            push_field(output, value.source())?;
        }
        ConfigurationValue::Unit(value) => {
            output.push(7);
            push_blob(output, value.canonical_value())?;
            push_field(output, value.source())?;
        }
        ConfigurationValue::TemperatureDifference(value) => {
            output.push(8);
            push_blob(output, value.canonical_value())?;
            push_field(output, value.source())?;
        }
    }
    Ok(())
}

fn decode_configuration_value(
    input: &[u8],
    cursor: &mut usize,
) -> Result<ConfigurationValue, InteractionError> {
    let tag = *input.get(*cursor).ok_or(InteractionError::MalformedValue)?;
    *cursor = cursor
        .checked_add(1)
        .ok_or(InteractionError::MalformedValue)?;
    match tag {
        1 => {
            let value = *input.get(*cursor).ok_or(InteractionError::MalformedValue)?;
            *cursor = cursor
                .checked_add(1)
                .ok_or(InteractionError::MalformedValue)?;
            match value {
                0 => Ok(ConfigurationValue::Bool(false)),
                1 => Ok(ConfigurationValue::Bool(true)),
                _ => Err(InteractionError::MalformedValue),
            }
        }
        2 => Ok(ConfigurationValue::U64(read_u64(input, cursor)?)),
        3 => Ok(ConfigurationValue::I64(read_i64(input, cursor)?)),
        4 => Ok(ConfigurationValue::Text(read_field(input, cursor)?)),
        5 => {
            let profile = conduit_core::KindId::from(read_field(input, cursor)?);
            let canonical = read_blob(input, cursor)?;
            conduit_core::StructuredConfigurationValue::new(profile, canonical)
                .map(ConfigurationValue::Structured)
                .ok_or(InteractionError::MalformedValue)
        }
        6..=8 => {
            let canonical = read_blob(input, cursor)?;
            let source = read_field(input, cursor)?;
            match tag {
                6 => conduit_core::QuantityConfigurationValue::parse(&source)
                    .ok()
                    .filter(|v| v.canonical_value() == canonical)
                    .map(ConfigurationValue::Quantity),
                7 => conduit_core::UnitConfigurationValue::parse(&source)
                    .ok()
                    .filter(|v| v.canonical_value() == canonical)
                    .map(ConfigurationValue::Unit),
                _ => conduit_core::ExactTemperatureDifferenceConfigurationValue::parse(&source)
                    .ok()
                    .filter(|v| v.canonical_value() == canonical)
                    .map(ConfigurationValue::TemperatureDifference),
            }
            .ok_or(InteractionError::MalformedValue)
        }
        _ => Err(InteractionError::MalformedValue),
    }
}
