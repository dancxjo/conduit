//! Bounded preparation-time ONNX signature inspection. No graph execution or I/O.
//!
//! The first profile admits primitive and inline tensor attributes. It excludes
//! nested graphs, sparse tensors, local functions and training graphs.

mod branches;
pub use branches::inspect_onnx_with_branches;
mod defaults;
#[cfg(target_has_atomic = "ptr")]
pub mod external;
pub use defaults::OnnxInputDefault;

use crate::{
    onnx_wire::{Fields, Value},
    ModelPortPresence,
};
use alloc::{string::String, vec::Vec};
use conduit_data::TensorElement;
use sha2::{Digest, Sha256};

pub const MAXIMUM_ONNX_BYTES: usize = 16 * 1024 * 1024;
pub const MAXIMUM_ONNX_FIELDS: usize = 65_536;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OnnxMetadataRefusal {
    InvalidVersion,
    ByteBound,
    Malformed,
    Unsupported,
    /// Zero-based wire positions in the outer graph. The payload was not traversed.
    NestedGraph {
        node: usize,
        attribute: usize,
    },
    MissingField,
    DuplicateField,
    PortBound,
    InvalidName,
    InvalidDimension,
    ExternalData,
    DigestMismatch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OnnxDimension {
    Fixed(u64),
    Symbol(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnnxPort {
    pub name: String,
    pub element: TensorElement,
    pub dimensions: Vec<OnnxDimension>,
    pub presence: ModelPortPresence,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnnxMetadata {
    pub sha256: [u8; 32],
    pub ir_version: u64,
    pub opsets: Vec<(String, u64)>,
    pub graph_name: String,
    pub inputs: Vec<OnnxPort>,
    pub input_defaults: Vec<OnnxInputDefault>,
    pub outputs: Vec<OnnxPort>,
}

type Refusal = OnnxMetadataRefusal;

/// Inspect only caller-supplied bytes; the digest is the raw file SHA-256.
/// Successful inspection is not operator validation or execution admission.
pub fn inspect_onnx(bytes: &[u8], expected_sha256: [u8; 32]) -> Result<OnnxMetadata, Refusal> {
    inspect_onnx_with_limit(bytes, expected_sha256, MAXIMUM_ONNX_BYTES)
}

pub(crate) fn inspect_onnx_with_limit(
    bytes: &[u8],
    expected_sha256: [u8; 32],
    maximum_bytes: usize,
) -> Result<OnnxMetadata, Refusal> {
    inspect_graph(bytes, expected_sha256, maximum_bytes, inspect_flat_node)
}

fn inspect_flat_node(bytes: &[u8], node: usize, _ir: u64) -> Result<(), Refusal> {
    let mut attribute = 0;
    visit(bytes, |f, v| match f {
        5 => {
            inspect_attribute(raw(v)?, node, attribute)?;
            attribute += 1;
            Ok(())
        }
        10 => Err(Refusal::Unsupported),
        _ => Ok(()),
    })
}

fn inspect_graph(
    bytes: &[u8],
    expected_sha256: [u8; 32],
    maximum_bytes: usize,
    mut inspect_node: impl FnMut(&[u8], usize, u64) -> Result<(), Refusal>,
) -> Result<OnnxMetadata, Refusal> {
    if bytes.is_empty() || bytes.len() > maximum_bytes {
        return Err(Refusal::ByteBound);
    }
    let sha256: [u8; 32] = Sha256::digest(bytes).into();
    if sha256 != expected_sha256 {
        return Err(Refusal::DigestMismatch);
    }
    let mut ir = None;
    let mut graph = None;
    let mut opsets = Vec::new();
    visit(bytes, |field, value| {
        match field {
            1 => set(&mut ir, version_number(value)?)?,
            7 => set(&mut graph, raw(value)?)?,
            8 => {
                if opsets.len() == 8 {
                    return Err(Refusal::Unsupported);
                }
                let mut domain = None;
                let mut version = None;
                visit(raw(value)?, |f, v| {
                    match f {
                        1 => set(&mut domain, text(v, true)?)?,
                        2 => set(&mut version, version_number(v)?)?,
                        _ => {}
                    }
                    Ok(())
                })?;
                let domain = domain.unwrap_or_default();
                if opsets.iter().any(|(d, _)| d == &domain) {
                    return Err(Refusal::DuplicateField);
                }
                opsets.push((domain, version.ok_or(Refusal::MissingField)?));
            }
            20 | 25 | 26 => return Err(Refusal::Unsupported),
            _ => {}
        }
        Ok(())
    })?;
    if opsets.is_empty() {
        return Err(Refusal::MissingField);
    }
    let ir_version = ir.ok_or(Refusal::MissingField)?;
    let mut result = OnnxMetadata {
        sha256,
        ir_version,
        opsets,
        graph_name: String::new(),
        inputs: Vec::new(),
        input_defaults: Vec::new(),
        outputs: Vec::new(),
    };
    let mut graph_name = None;
    let graph = graph.ok_or(Refusal::MissingField)?;
    let mut node = 0;
    visit(graph, |field, value| {
        match field {
            1 => {
                inspect_node(raw(value)?, node, ir_version)?;
                node += 1;
            }
            2 => set(&mut graph_name, text(value, false)?)?,
            5 => inspect_inline_tensor(raw(value)?)?,
            11 | 12 => {
                if result.inputs.len() + result.outputs.len() == 32 {
                    return Err(Refusal::PortBound);
                }
                let port = port(raw(value)?, field == 11, ir_version)?;
                let ports = if field == 11 {
                    &mut result.inputs
                } else {
                    &mut result.outputs
                };
                if ports.iter().any(|p| p.name == port.name) {
                    return Err(Refusal::DuplicateField);
                }
                ports.push(port);
            }
            15 => return Err(Refusal::Unsupported),
            _ => {}
        }
        Ok(())
    })?;
    result.graph_name = graph_name.ok_or(Refusal::MissingField)?;
    if result.inputs.is_empty() || result.outputs.is_empty() {
        return Err(Refusal::MissingField);
    }
    defaults::inspect(bytes, graph, &mut result)?;
    Ok(result)
}

fn inspect_inline_tensor(bytes: &[u8]) -> Result<(), Refusal> {
    visit(bytes, |field, value| {
        if field == 13 || (field == 14 && integer(value)? != 0) {
            return Err(Refusal::ExternalData);
        }
        Ok(())
    })
}

fn inspect_attribute(bytes: &[u8], node: usize, attribute: usize) -> Result<(), Refusal> {
    let mut name = None;
    let mut remaining = MAXIMUM_ONNX_FIELDS;
    let mut attribute_type = None;
    let mut payload_type = None;
    visit(bytes, |field, value| {
        let kind = match (field, value) {
            (1, _) => return set(&mut name, text(value, false)?),
            (13, Value::Bytes(_)) => return Ok(()),
            (20, Value::Integer(kind)) => return set(&mut attribute_type, kind),
            (2, Value::Fixed32) => 1,
            (3, Value::Integer(_)) => 2,
            (4, Value::Bytes(_)) => 3,
            (5, Value::Bytes(tensor)) => {
                inspect_inline_tensor(tensor)?;
                4
            }
            // AttributeProto.g and .graphs can conceal more operators and
            // initializers. Never return a partial outer operator inventory.
            (6 | 11, Value::Bytes(_)) => return Err(Refusal::NestedGraph { node, attribute }),
            (7, Value::Bytes(data)) => {
                if !data.len().is_multiple_of(4) {
                    return Err(Refusal::Malformed);
                }
                remaining = remaining
                    .checked_sub(data.len() / 4)
                    .ok_or(Refusal::Malformed)?;
                6
            }
            (8, Value::Bytes(data)) => {
                remaining = Fields::new(data, remaining)
                    .consume_packed_integers()
                    .map_err(|_| Refusal::Malformed)?;
                7
            }
            (7, Value::Fixed32) | (8, Value::Integer(_)) => {
                remaining = remaining.checked_sub(1).ok_or(Refusal::Malformed)?;
                u64::from(field - 1)
            }
            (9, Value::Bytes(_)) => 8,
            _ => return Err(Refusal::Unsupported),
        };
        if matches!(kind, 1..=4) || payload_type != Some(kind) {
            set(&mut payload_type, kind)?;
        }
        Ok(())
    })?;
    if name.is_none() || attribute_type.is_none() || payload_type != attribute_type {
        return Err(Refusal::Unsupported);
    }
    Ok(())
}

fn port(bytes: &[u8], input: bool, ir: u64) -> Result<OnnxPort, Refusal> {
    let mut name = None;
    let mut value_type = None;
    visit(bytes, |f, v| {
        match f {
            1 => set(&mut name, text(v, false)?)?,
            2 => set(&mut value_type, raw(v)?)?,
            _ => {}
        }
        Ok(())
    })?;
    let (tensor, presence) = port_type(value_type.ok_or(Refusal::MissingField)?, input, ir)?;
    let mut element = None;
    let mut shape = None;
    visit(tensor, |f, v| {
        match f {
            1 => set(&mut element, dtype(integer(v)?)?)?,
            2 => set(&mut shape, raw(v)?)?,
            _ => {}
        }
        Ok(())
    })?;
    let mut dimensions = Vec::new();
    visit(shape.ok_or(Refusal::MissingField)?, |f, v| {
        if f == 1 {
            if dimensions.len() == 8 {
                return Err(Refusal::InvalidDimension);
            }
            let mut dimension = None;
            visit(raw(v)?, |f, v| {
                match f {
                    1 => {
                        let n = positive(v)?;
                        if n > i64::MAX as u64 {
                            return Err(Refusal::InvalidDimension);
                        }
                        set(&mut dimension, OnnxDimension::Fixed(n))?;
                    }
                    2 => set(&mut dimension, OnnxDimension::Symbol(text(v, false)?))?,
                    _ => {}
                }
                Ok(())
            })?;
            dimensions.push(dimension.ok_or(Refusal::InvalidDimension)?);
        }
        Ok(())
    })?;
    // An explicitly present empty shape is a scalar. The shape Option above
    // still refuses absent/unknown shapes rather than coercing them to rank zero.
    Ok(OnnxPort {
        name: name.ok_or(Refusal::MissingField)?,
        element: element.ok_or(Refusal::MissingField)?,
        dimensions,
        presence,
    })
}

// Exactly one tensor alternative, or one dynamic Optional<Tensor> input.
// No recursive Core Option decoder or I/O is added here.
fn port_type(bytes: &[u8], input: bool, ir: u64) -> Result<(&[u8], ModelPortPresence), Refusal> {
    let mut choice = None;
    visit(bytes, |field, value| {
        match field {
            1 => set(&mut choice, (raw(value)?, ModelPortPresence::Required))?,
            9 => {
                if !input {
                    return Err(Refusal::Unsupported);
                }
                // ONNX dynamic optional types were introduced in IR8.
                if ir < 8 {
                    return Err(Refusal::InvalidVersion);
                }
                let mut element = None;
                visit(raw(value)?, |field, value| {
                    if field == 1 {
                        set(&mut element, raw(value)?)?;
                    }
                    Ok(())
                })?;
                let tensor = required_tensor_type(element.ok_or(Refusal::MissingField)?)?;
                set(&mut choice, (tensor, ModelPortPresence::Optional))?;
            }
            4 | 5 | 7 | 8 => return Err(Refusal::Unsupported),
            _ => {}
        }
        Ok(())
    })?;
    choice.ok_or(Refusal::MissingField)
}
fn required_tensor_type(bytes: &[u8]) -> Result<&[u8], Refusal> {
    let mut tensor = None;
    visit(bytes, |field, value| {
        match field {
            1 => set(&mut tensor, raw(value)?)?,
            4 | 5 | 7 | 8 | 9 => return Err(Refusal::Unsupported),
            _ => {}
        }
        Ok(())
    })?;
    tensor.ok_or(Refusal::MissingField)
}

fn dtype(value: u64) -> Result<TensorElement, Refusal> {
    Ok(match value {
        1 => TensorElement::F32,
        2 => TensorElement::U8,
        3 => TensorElement::I8,
        4 => TensorElement::U16,
        5 => TensorElement::I16,
        6 => TensorElement::I32,
        7 => TensorElement::I64,
        11 => TensorElement::F64,
        12 => TensorElement::U32,
        13 => TensorElement::U64,
        _ => return Err(Refusal::Unsupported),
    })
}

/// Exact operator inventory for the existing attribute-free metadata profile.
/// This is evidence for an explicit Back profile, not execution admission.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct OnnxOperator {
    pub domain: String,
    pub name: String,
}

pub fn inspect_onnx_operators(
    bytes: &[u8],
    expected_sha256: [u8; 32],
) -> Result<Vec<OnnxOperator>, OnnxMetadataRefusal> {
    // Reuse every existing envelope, extent and nested-resource refusal.
    inspect_onnx(bytes, expected_sha256)?;
    inspected_onnx_operators(bytes)
}

// Call only with the same immutable bytes whose full metadata was inspected.
pub(crate) fn inspected_onnx_operators(bytes: &[u8]) -> Result<Vec<OnnxOperator>, Refusal> {
    let mut graph = None;
    visit(bytes, |field, value| {
        if field == 7 {
            set(&mut graph, raw(value)?)?;
        }
        Ok(())
    })?;
    let mut operators = Vec::new();
    visit(graph.ok_or(Refusal::MissingField)?, |field, value| {
        if field != 1 {
            return Ok(());
        }
        let operator = operator(raw(value)?)?;
        if !operators.contains(&operator) {
            operators.push(operator);
        }
        Ok(())
    })?;
    operators.sort();
    Ok(operators)
}

fn operator(bytes: &[u8]) -> Result<OnnxOperator, Refusal> {
    let mut name = None;
    let mut domain = None;
    visit(bytes, |f, v| {
        match f {
            4 => set(&mut name, text(v, false)?)?,
            7 => set(&mut domain, text(v, true)?)?,
            _ => {}
        }
        Ok(())
    })?;
    Ok(OnnxOperator {
        domain: domain.unwrap_or_default(),
        name: name.ok_or(Refusal::MissingField)?,
    })
}

fn visit<'a>(
    bytes: &'a [u8],
    mut f: impl FnMut(u32, Value<'a>) -> Result<(), Refusal>,
) -> Result<(), Refusal> {
    let mut fields = Fields::new(bytes, MAXIMUM_ONNX_FIELDS);
    while let Some((field, value)) = fields.next().map_err(|_| Refusal::Malformed)? {
        f(field, value)?;
    }
    Ok(())
}
fn raw(value: Value<'_>) -> Result<&[u8], Refusal> {
    if let Value::Bytes(bytes) = value {
        Ok(bytes)
    } else {
        Err(Refusal::Malformed)
    }
}
fn integer(value: Value<'_>) -> Result<u64, Refusal> {
    if let Value::Integer(n) = value {
        Ok(n)
    } else {
        Err(Refusal::Malformed)
    }
}
fn positive(value: Value<'_>) -> Result<u64, Refusal> {
    let n = integer(value)?;
    if n == 0 {
        Err(Refusal::InvalidDimension)
    } else {
        Ok(n)
    }
}
fn version_number(value: Value<'_>) -> Result<u64, Refusal> {
    let n = integer(value)?;
    if n == 0 || n > i64::MAX as u64 {
        Err(Refusal::InvalidVersion)
    } else {
        Ok(n)
    }
}
fn text(value: Value<'_>, empty: bool) -> Result<String, Refusal> {
    let bytes = raw(value)?;
    if bytes.len() > 128 || (!empty && bytes.is_empty()) || bytes.contains(&0) {
        return Err(Refusal::InvalidName);
    }
    core::str::from_utf8(bytes)
        .map(String::from)
        .map_err(|_| Refusal::InvalidName)
}
fn set<T>(slot: &mut Option<T>, value: T) -> Result<(), Refusal> {
    if slot.is_some() {
        Err(Refusal::DuplicateField)
    } else {
        *slot = Some(value);
        Ok(())
    }
}
