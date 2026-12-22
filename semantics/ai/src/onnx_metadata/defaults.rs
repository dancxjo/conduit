//! Inline graph-input defaults only. Ordinary weights and output constants
//! are not caller inputs. Their bytes stay in the admitted artifact.
use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnnxInputDefault {
    pub graph_name: String,
    pub dimensions: Vec<u64>,
    pub raw_sha256: [u8; 32],
    pub(crate) range: core::ops::Range<usize>,
}

pub(super) fn inspect(
    artifact: &[u8],
    graph: &[u8],
    metadata: &mut OnnxMetadata,
) -> Result<(), Refusal> {
    // GraphProto fields can appear in any order. A second bounded traversal
    // avoids storing every weight while waiting for the input declarations.
    visit(graph, |field, value| {
        if field != 5 {
            return Ok(());
        }
        let tensor = raw(value)?;
        let mut name = None;
        visit(tensor, |field, value| {
            if field == 8 {
                set(&mut name, raw(value)?)?;
            }
            Ok(())
        })?;
        let Some(port) = metadata
            .inputs
            .iter()
            .find(|port| Some(port.name.as_bytes()) == name)
        else {
            return Ok(());
        };
        if metadata.ir_version < 4 || port.presence != ModelPortPresence::Required {
            return Err(Refusal::Unsupported);
        }
        if metadata
            .input_defaults
            .iter()
            .any(|item| item.graph_name == port.name)
        {
            return Err(Refusal::DuplicateField);
        }
        metadata
            .input_defaults
            .push(default_tensor(artifact, tensor, port)?);
        Ok(())
    })
}

fn default_tensor(
    artifact: &[u8],
    tensor: &[u8],
    port: &OnnxPort,
) -> Result<OnnxInputDefault, Refusal> {
    let mut dimensions = Vec::new();
    let mut element = None;
    let mut data = None;
    let mut location = None;
    let mut dimension = |n: u64| {
        if n == 0 || n > i64::MAX as u64 || dimensions.len() >= port.dimensions.len() {
            return Err(Refusal::InvalidDimension);
        }
        let axis = &port.dimensions[dimensions.len()];
        if matches!(axis,OnnxDimension::Fixed(size) if *size!=n)
            || port
                .dimensions
                .iter()
                .zip(&dimensions)
                .any(|(prior, size)| prior == axis && *size != n)
        {
            return Err(Refusal::InvalidDimension);
        }
        dimensions.push(n);
        Ok(())
    };
    visit(tensor, |field, value| {
        match (field, value) {
            (1, Value::Integer(n)) => dimension(n)?,
            (1, Value::Bytes(packed)) => {
                let mut fields = Fields::new(packed, 8);
                while let Some(n) = fields
                    .next_packed_integer()
                    .map_err(|_| Refusal::Malformed)?
                {
                    dimension(n)?;
                }
            }
            (2, _) => set(&mut element, dtype(integer(value)?)?)?,
            (9, _) => set(&mut data, raw(value)?)?,
            (14, _) => set(&mut location, integer(value)?)?,
            (8 | 12, Value::Bytes(_)) => {}
            _ => return Err(Refusal::Unsupported),
        }
        Ok(())
    })?;
    if element.ok_or(Refusal::MissingField)? != port.element {
        return Err(Refusal::Unsupported);
    }
    if dimensions.len() != port.dimensions.len() {
        return Err(Refusal::InvalidDimension);
    }
    let data = data.ok_or(Refusal::MissingField)?;
    let size = dimensions
        .iter()
        .try_fold(port.element.byte_width(), |size, n| size.checked_mul(*n))
        .ok_or(Refusal::ByteBound)?;
    if size != data.len() as u64 {
        return Err(Refusal::ByteBound);
    }
    // raw() returns a subslice of the original protobuf, never a decoded copy.
    let start = (data.as_ptr() as usize)
        .checked_sub(artifact.as_ptr() as usize)
        .ok_or(Refusal::Malformed)?;
    let end = start
        .checked_add(data.len())
        .filter(|end| *end <= artifact.len())
        .ok_or(Refusal::Malformed)?;
    Ok(OnnxInputDefault {
        graph_name: port.name.clone(),
        dimensions,
        raw_sha256: Sha256::digest(data).into(),
        range: start..end,
    })
}
