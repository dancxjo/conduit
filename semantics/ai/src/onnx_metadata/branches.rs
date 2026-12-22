//! Opt-in metadata inspection only. No graph rewriting or execution eligibility.
use super::*;
use alloc::collections::BTreeSet;

/// Inspect both arms of standard-domain single-output If nodes. Returns no
/// partial operator inventory. The ordinary resource binder stays flat-only.
pub fn inspect_onnx_with_branches(
    bytes: &[u8],
    expected_sha256: [u8; 32],
) -> Result<(OnnxMetadata, Vec<OnnxOperator>), Refusal> {
    let mut inventory = Inventory::default();
    let metadata = inspect_graph(
        bytes,
        expected_sha256,
        MAXIMUM_ONNX_BYTES,
        |node, index, ir| {
            let op = inventory.record(node)?;
            if op.name == "If" && op.domain.is_empty() {
                inventory.conditional(node, ir)
            } else {
                inspect_flat_node(node, index, ir)
            }
        },
    )?;
    Ok((metadata, inventory.operators.into_iter().collect()))
}

#[derive(Default)]
struct Inventory {
    nodes: usize,
    operators: BTreeSet<OnnxOperator>,
}

impl Inventory {
    fn record(&mut self, bytes: &[u8]) -> Result<OnnxOperator, Refusal> {
        if self.nodes >= 4096 {
            return Err(Refusal::Unsupported);
        }
        self.nodes += 1;
        let op = operator(bytes)?;
        self.operators.insert(op.clone());
        Ok(op)
    }

    fn conditional(&mut self, bytes: &[u8], ir: u64) -> Result<(), Refusal> {
        let (mut condition, mut output, mut yes, mut no) = (None, None, None, None);
        visit(bytes, |field, value| match field {
            1 => set(&mut condition, text(value, false)?),
            2 => set(&mut output, text(value, false)?),
            5 => {
                let (name, graph) = branch_attribute(raw(value)?)?;
                let slot = match name.as_str() {
                    "then_branch" => &mut yes,
                    "else_branch" => &mut no,
                    _ => return Err(Refusal::Unsupported),
                };
                set(slot, self.arm(graph, ir)?)
            }
            3 | 4 | 6 | 7 | 9 => Ok(()),
            _ => Err(Refusal::Unsupported),
        })?;
        if condition.is_none() || output.is_none() || yes.is_none() || no.is_none() {
            return Err(Refusal::MissingField);
        }
        if yes != no {
            return Err(Refusal::Unsupported);
        }
        Ok(())
    }

    fn arm(&mut self, graph: &[u8], ir: u64) -> Result<TensorElement, Refusal> {
        let mut output = None;
        let mut name = None;
        let mut nodes = 0;
        visit(graph, |field, value| match field {
            1 => {
                let node = raw(value)?;
                let op = self.record(node)?;
                if op.name == "If" && op.domain.is_empty() {
                    return Err(Refusal::Unsupported);
                }
                inspect_flat_node(node, nodes, ir)?;
                nodes += 1;
                Ok(())
            }
            2 => set(&mut name, text(value, false)?),
            12 => set(&mut output, port(raw(value)?, false, ir)?.element),
            // No branch-local inputs, initializers, sparse data or other resources.
            _ => Err(Refusal::Unsupported),
        })?;
        if nodes == 0 || name.is_none() {
            return Err(Refusal::MissingField);
        }
        output.ok_or(Refusal::MissingField)
    }
}

fn branch_attribute(bytes: &[u8]) -> Result<(String, &[u8]), Refusal> {
    let (mut name, mut graph, mut kind) = (None, None, None);
    visit(bytes, |field, value| match field {
        1 => set(&mut name, text(value, false)?),
        6 => set(&mut graph, raw(value)?),
        20 => set(&mut kind, integer(value)?),
        _ => Err(Refusal::Unsupported),
    })?;
    if kind != Some(5) {
        return Err(Refusal::Unsupported);
    }
    Ok((
        name.ok_or(Refusal::MissingField)?,
        graph.ok_or(Refusal::MissingField)?,
    ))
}
