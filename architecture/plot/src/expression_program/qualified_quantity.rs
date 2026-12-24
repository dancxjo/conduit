//! Physical expression meaning is distinct from its qualified evidence carrier.
use super::*;
use conduit_core::{CheckedValueContract, ValueConstraint};

pub(super) fn checked_node(
    checked: &CheckedExpression,
    value: PortableExpressionNode,
) -> PortableExpressionNode {
    PortableExpressionNode {
        value_type: checked
            .value_type
            .structured_info_type_with(&checked.semantic_structures)
            .expect("checked qualified output Type"),
        operation: PortableExpressionOperation::QualifiedQuantity {
            input: checked
                .input_value_contract
                .clone()
                .expect("qualified input"),
            output: checked
                .output_value_contract
                .clone()
                .expect("qualified output"),
            physical_input: checked
                .qualified_quantity_input
                .as_ref()
                .expect("qualified physical input")
                .structured_info_type_with(&checked.semantic_structures)
                .expect("checked physical input Type"),
            value: Box::new(value),
        },
    }
}

pub(super) fn validate(
    program: &PortableExpressionProgram,
) -> Result<(), PortableExpressionProgramRefusal> {
    let invalid = PortableExpressionProgramRefusal::MalformedEncoding;
    let PortableExpressionOperation::QualifiedQuantity {
        input,
        output,
        physical_input,
        value,
    } = &program.root.operation
    else {
        return Err(invalid);
    };
    if program.root.value_type != program.output_type {
        return Err(invalid);
    }
    fn physical_kind(contract: &CheckedValueContract) -> Option<&conduit_core::KindId> {
        let [ValueConstraint::NearQuantity { source_kind, .. }] = contract.constraints.as_slice()
        else {
            return None;
        };
        crate::expression_quantity::is_quantity(source_kind.as_str()).then_some(source_kind)
    }
    if Some(&crate::expression_definition::expression_port_kind(
        physical_input,
    )?) != physical_kind(input)
        || Some(&crate::expression_definition::expression_port_kind(
            &value.value_type,
        )?) != physical_kind(output)
    {
        return Err(invalid);
    }
    fn body(node: &PortableExpressionNode, input: &StructuredInfoType) -> bool {
        use crate::{BinaryOperator as B, UnaryOperator as U};
        match &node.operation {
            PortableExpressionOperation::Input => &node.value_type == input,
            // Text literals have no capsule to validate in push_node. Recheck
            // the spelling against the physical leaf before admitting its tag.
            PortableExpressionOperation::Literal(text) => {
                crate::expression_evaluate::literal_primitive_bytes(&node.value_type, text).is_ok()
            }
            PortableExpressionOperation::CanonicalLiteral(_)
            | PortableExpressionOperation::Constant(_) => true,
            PortableExpressionOperation::Unary {
                operator: U::Negate,
                operand,
            } => {
                // Scalar is the only signed primitive in this physical grammar.
                // A matching Quantity tag does not authorize unary negation.
                matches!(node.value_type.shape(), conduit_core::StructuredInfoTypeShape::Leaf(kind)
                    if kind.as_str() == conduit_core::SCALAR_INFO_ID)
                    && operand.value_type == node.value_type
                    && body(operand, input)
            }
            PortableExpressionOperation::Binary {
                operator: op @ (B::Add | B::Subtract | B::Multiply | B::Divide),
                left,
                right,
                ..
            } => {
                let kind = |ty: &StructuredInfoType| {
                    crate::expression_definition::expression_port_kind(ty).ok()
                };
                let (Some(l), Some(r), Some(result)) = (
                    kind(&left.value_type),
                    kind(&right.value_type),
                    kind(&node.value_type),
                ) else {
                    return false;
                };
                let typed =
                    match crate::expression_quantity::result_kind(*op, l.as_str(), r.as_str()) {
                        Some(Ok(expected)) => expected == result,
                        Some(Err(())) => false,
                        None => l == r && r == result && l.as_str() == conduit_core::SCALAR_INFO_ID,
                    };
                typed && body(left, input) && body(right, input)
            }
            _ => false,
        }
    }
    if !matches!(
        value.operation,
        PortableExpressionOperation::Unary { .. } | PortableExpressionOperation::Binary { .. }
    ) || !body(value, physical_input)
    {
        return Err(invalid);
    }
    Ok(())
}
