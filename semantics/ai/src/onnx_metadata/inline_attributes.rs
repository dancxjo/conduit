//! Resource inspection for the bounded inline attributes used by the VITS graph.
//! ONNX AttributeProto field numbers and selectors are distinct.

use super::{integer, raw, set, text, visit, Refusal, Value};

pub(super) fn inspect(bytes: &[u8]) -> Result<(), Refusal> {
    let mut name = None;
    let mut selector = None;
    let mut value_type = None;
    visit(bytes, |field, value| {
        let kind = match field {
            1 => return set(&mut name, text(value, false)?),
            13 => {
                raw(value)?;
                return Ok(());
            }
            20 => return set(&mut selector, integer(value)?),
            2 if value == Value::Fixed32 => 1,            // FLOAT
            3 if matches!(value, Value::Integer(_)) => 2, // INT
            4 if matches!(value, Value::Bytes(_)) => 3,   // STRING
            5 => {
                inspect_tensor(raw(value)?)?;
                4 // TENSOR
            }
            8 => {
                match value {
                    Value::Integer(_) => {}
                    Value::Bytes(packed) => validate_packed_integers(packed)?,
                    _ => return Err(Refusal::Malformed),
                }
                7 // INTS
            }
            2..=4 => return Err(Refusal::Malformed),
            _ => return Err(Refusal::Unsupported),
        };
        // Only INTS has repeated storage. A selector must never obscure
        // another payload with a different resource-custody interpretation.
        if value_type == Some(7) && kind == 7 {
            return Ok(());
        }
        set(&mut value_type, kind)
    })?;
    if name.is_none() || value_type.is_none() || selector.is_none() {
        return Err(Refusal::MissingField);
    }
    if selector != value_type {
        return Err(Refusal::Unsupported);
    }
    Ok(())
}

pub(super) fn inspect_tensor(bytes: &[u8]) -> Result<(), Refusal> {
    visit(bytes, |field, value| match field {
        13 => Err(Refusal::ExternalData),
        14 if integer(value)? != 0 => Err(Refusal::ExternalData),
        1 | 2 | 4..=12 | 14 => Ok(()),
        // Tensor segments and extension fields are outside this profile.
        _ => Err(Refusal::Unsupported),
    })
}

fn validate_packed_integers(bytes: &[u8]) -> Result<(), Refusal> {
    // Each member is a signed int64 on the wire, encoded as a bounded varint.
    let mut width = 0;
    for &byte in bytes {
        width += 1;
        if width == 10 && byte > 1 {
            return Err(Refusal::Malformed);
        }
        if byte & 128 == 0 {
            width = 0;
        }
    }
    if width == 0 {
        Ok(())
    } else {
        Err(Refusal::Malformed)
    }
}
