//! Prepare constructor children and preserve exact canonical framing.
use super::*;

pub(super) fn child(
    program: ProgramView<'_>,
    node: &PortableExpressionNode,
    prepared_input: &PreparedInput,
) -> Result<PreparedChild, Refusal> {
    child_scoped(program, node, prepared_input, &[])
}

pub(super) fn child_scoped(
    program: ProgramView<'_>,
    node: &PortableExpressionNode,
    prepared_input: &PreparedInput,
    locals: &[StructuredInfoType],
) -> Result<PreparedChild, Refusal> {
    let child = ProgramView {
        input_maximum_bytes: program.input_maximum_bytes,
        input_type: program.input_type,
        output_type: &node.value_type,
        root: node,
    };
    // Preserve independent canonical Type validation during preparation, then
    // compare with the evaluator's immutable prefix before releasing this copy.
    let type_prefix = node
        .value_type
        .canonical_bytes()
        .map_err(|_| Refusal::InvalidProgram)?;
    let leaf = matches!(node.value_type.shape(), StructuredInfoTypeShape::Leaf(_));
    let expected_prefix = if leaf {
        drop(type_prefix);
        None
    } else {
        Some(type_prefix)
    };
    let evaluator = match constant_child(node) {
        Some(constant) => constant,
        None => ChildEvaluator::Dynamic(Box::new(
            PreparedPortableExpressionEvaluator::prepare_scoped(
                child,
                prepared_input.clone(),
                locals,
            )?,
        )),
    };
    if let Some(expected) = expected_prefix {
        if evaluator.output_type_prefix() != Some(expected.as_slice()) {
            return Err(Refusal::InvalidProgram);
        }
    }
    Ok(PreparedChild {
        output: if leaf {
            ChildOutput::Leaf
        } else {
            ChildOutput::Structured
        },
        evaluator,
    })
}

/// Cache only ordinary Boolean/octet leaves using the existing literal codec.
/// Other Types, predicates and expression operations retain normal preparation.
/// Codec refusal falls back without changing its original refusal phase.
pub(super) fn constant_child(node: &PortableExpressionNode) -> Option<ChildEvaluator> {
    if !matches!(node.value_type.shape(), StructuredInfoTypeShape::Leaf(_))
        || !matches!(
            super::super::leaf_kind(&node.value_type).ok()?,
            conduit_core::PrimitiveInfoKind::Bool | conduit_core::PrimitiveInfoKind::U8
        )
    {
        return None;
    }
    let encoded = match &node.operation {
        PortableExpressionOperation::Literal(literal) => {
            crate::expression_evaluate::literal_primitive_bytes(&node.value_type, literal).ok()?
        }
        PortableExpressionOperation::Constant(value) if value.value_type() == &node.value_type => {
            let conduit_core::StructuredInfoValueShape::Leaf(bytes) = value.shape() else {
                return None;
            };
            bytes.to_vec()
        }
        _ => return None,
    };
    Some(ChildEvaluator::Constant { encoded })
}
