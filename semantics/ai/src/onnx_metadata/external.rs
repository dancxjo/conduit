//! Resolve whole, already admitted external tensors without following a path.
//! The resulting standalone bytes require independent model admission.
use super::*;
use crate::{fixed_tensor_resource::AdmittedFixedTensorResource, AdmittedModelResource};

pub const MAXIMUM_EXTERNAL_INITIALIZERS: usize = 32;

/// Ordered by external initializer occurrence. The caller supplies the reviewed
/// raw SHA-256 independently of the tensor's existing content and read grant.
pub struct ExternalInitializer<'a> {
    pub name: &'a str,
    pub location: &'a str,
    pub sha256: [u8; 32],
    pub resource: &'a AdmittedFixedTensorResource,
}

/// Both graph identities are independently pinned. No new grant is minted.
/// The byte bound applies to each graph, including all embedded weights.
pub fn materialize(
    source: &AdmittedModelResource,
    source_sha256: [u8; 32],
    bindings: &[ExternalInitializer<'_>],
    inline_sha256: [u8; 32],
    maximum_bytes: usize,
) -> Result<Vec<u8>, OnnxMetadataRefusal> {
    let input = source.bytes();
    let limit = maximum_bytes.min(MAXIMUM_ONNX_BYTES);
    if input.is_empty() || input.len() > limit {
        return Err(Refusal::ByteBound);
    }
    if source.artifact().format_profile != crate::imported_onnx::ONNX_FORMAT_PROFILE {
        return Err(Refusal::Unsupported);
    }
    if <[u8; 32]>::from(Sha256::digest(input)) != source_sha256 {
        return Err(Refusal::DigestMismatch);
    }
    if bindings.is_empty() || bindings.len() > MAXIMUM_EXTERNAL_INITIALIZERS {
        return Err(Refusal::ExternalData);
    }
    for (i, b) in bindings.iter().enumerate() {
        if b.name.len() > 128 || b.location.len() > 128 {
            return Err(Refusal::InvalidName);
        }
        if bindings[..i]
            .iter()
            .any(|prior| prior.location == b.location || prior.name == b.name)
        {
            return Err(Refusal::DuplicateField);
        }
    }
    let mut graph = None;
    fields(input, |tag, value, span| {
        if tag == 7 {
            set(&mut graph, (raw(value)?, span))?;
        }
        Ok(())
    })?;
    let (graph, graph_span) = graph.ok_or(Refusal::MissingField)?;
    let mut changes = Vec::with_capacity(bindings.len());
    let mut size = graph.len();
    let mut remaining = limit;
    fields(graph, |tag, value, span| {
        if tag != 5 {
            return Ok(());
        }
        let tensor = raw(value)?;
        let mut external = false;
        let mut name = None;
        visit(tensor, |tag, value| {
            if tag == 8 {
                set(&mut name, raw(value)?)?;
            }
            external |= tag == 13 || (tag == 14 && integer(value)? != 0);
            Ok(())
        })?;
        if external {
            let binding = bindings.get(changes.len()).ok_or(Refusal::ExternalData)?;
            let bytes = binding.resource.bytes();
            remaining = remaining
                .checked_sub(bytes.len())
                .ok_or(Refusal::ByteBound)?;
            let keep = verify(tensor, binding)?;
            let length = keep + encoded_size(bytes.len());
            size = size - span.len() + encoded_size(length);
            changes.push((span, tensor, bytes, length));
        } else if bindings.iter().any(|b| Some(b.name.as_bytes()) == name) {
            return Err(Refusal::DuplicateField);
        }
        Ok(())
    })?;
    if changes.len() != bindings.len() {
        return Err(Refusal::ExternalData);
    }
    let total = input.len() - graph_span.len() + encoded_size(size);
    if total > limit {
        return Err(Refusal::ByteBound);
    }
    let mut output = Vec::with_capacity(total);
    output.extend_from_slice(&input[..graph_span.start]);
    header(&mut output, 7, size);
    let mut cursor = 0;
    for (span, tensor, bytes, length) in changes {
        output.extend_from_slice(&graph[cursor..span.start]);
        header(&mut output, 5, length);
        fields(tensor, |tag, _, range| {
            if !matches!(tag, 13 | 14) {
                output.extend_from_slice(&tensor[range]);
            }
            Ok(())
        })?;
        header(&mut output, 9, bytes.len());
        output.extend_from_slice(bytes);
        cursor = span.end;
    }
    output.extend_from_slice(&graph[cursor..]);
    output.extend_from_slice(&input[graph_span.end..]);
    inspect_onnx_with_limit(&output, inline_sha256, limit)?;
    Ok(output)
}

fn verify(tensor: &[u8], b: &ExternalInitializer<'_>) -> Result<usize, Refusal> {
    let mut name = None;
    let mut location = None;
    let mut storage = None;
    let mut element = None;
    let mut keep = 0;
    let descriptor = b.resource.tensor();
    let mut dims = descriptor.dimensions.as_slice().iter();
    let mut dimension = |n| {
        if dims.next() != Some(&n) {
            return Err(Refusal::InvalidDimension);
        }
        Ok(())
    };
    fields(tensor, |tag, value, span| {
        match (tag, value) {
            (1, Value::Integer(n)) => dimension(n)?,
            (1, Value::Bytes(packed)) => {
                let mut values = Fields::new(packed, 8);
                while let Some(n) = values
                    .next_packed_integer()
                    .map_err(|_| Refusal::Malformed)?
                {
                    dimension(n)?;
                }
            }
            (2, _) => set(&mut element, dtype(integer(value)?)?)?,
            (8, _) => set(&mut name, text(value, false)?)?,
            (12, Value::Bytes(_)) => {}
            (13, _) => set(&mut location, location_label(raw(value)?)?)?,
            (14, _) => set(&mut storage, integer(value)?)?,
            _ => return Err(Refusal::Unsupported),
        }
        if !matches!(tag, 13 | 14) {
            keep += span.len();
        }
        Ok(())
    })?;
    if dims.next().is_some() {
        return Err(Refusal::InvalidDimension);
    }
    if element != Some(descriptor.element) {
        return Err(Refusal::Unsupported);
    }
    if storage != Some(1)
        || name.as_deref() != Some(b.name)
        || location.as_deref() != Some(b.location)
    {
        return Err(Refusal::ExternalData);
    }
    if <[u8; 32]>::from(Sha256::digest(b.resource.bytes())) != b.sha256 {
        return Err(Refusal::DigestMismatch);
    }
    Ok(keep)
}

fn location_label(entry: &[u8]) -> Result<String, Refusal> {
    let mut key = None;
    let mut label = None;
    visit(entry, |tag, value| match tag {
        1 => set(&mut key, text(value, false)?),
        2 => set(&mut label, text(value, false)?),
        _ => Err(Refusal::ExternalData),
    })?;
    let label = label.ok_or(Refusal::ExternalData)?;
    if key.as_deref() != Some("location")
        || label.starts_with('.')
        || !label
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
    {
        return Err(Refusal::ExternalData);
    }
    Ok(label)
}

fn fields<'a>(
    bytes: &'a [u8],
    mut f: impl FnMut(u32, Value<'a>, core::ops::Range<usize>) -> Result<(), Refusal>,
) -> Result<(), Refusal> {
    let mut fields = Fields::new(bytes, MAXIMUM_ONNX_FIELDS);
    let mut start = 0;
    while let Some((tag, value)) = fields.next().map_err(|_| Refusal::Malformed)? {
        let end = bytes.len() - fields.suffix().len();
        f(tag, value, start..end)?;
        start = end;
    }
    Ok(())
}

// Graph, initializer and raw_data all have one-byte length-delimited keys.
fn encoded_size(n: usize) -> usize {
    1 + ((usize::BITS - n.leading_zeros()).max(1) as usize).div_ceil(7) + n
}
fn header(output: &mut Vec<u8>, tag: u8, mut n: usize) {
    output.push((tag << 3) | 2);
    while n >= 128 {
        output.push((n as u8 & 127) | 128);
        n >>= 7;
    }
    output.push(n as u8);
}
