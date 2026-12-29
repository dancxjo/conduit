//! Prepare typed expression nodes and admit all result storage before Play.
use super::*;

pub(super) fn prepare_node(
    node: &PortableExpressionNode,
    input_type: &conduit_core::StructuredInfoType,
    prepared_input: &PreparedInput,
) -> Result<PreparedNode, Refusal> {
    prepare_scoped(node, input_type, prepared_input, &[])
}

pub(super) fn prepare_scoped(
    node: &PortableExpressionNode,
    input_type: &conduit_core::StructuredInfoType,
    prepared_input: &PreparedInput,
    locals: &[conduit_core::StructuredInfoType],
) -> Result<PreparedNode, Refusal> {
    prepare_with_writer(node, input_type, prepared_input, locals, None)
}

fn prepare_with_writer(
    node: &PortableExpressionNode,
    input_type: &conduit_core::StructuredInfoType,
    prepared_input: &PreparedInput,
    locals: &[conduit_core::StructuredInfoType],
    inherited: Option<&crate::mathematical_value::PreparedArithmetic>,
) -> Result<PreparedNode, Refusal> {
    let kind = leaf_kind(&node.value_type)?;
    let child = |node| prepare_scoped(node, input_type, prepared_input, locals);
    let operation = match &node.operation {
        PortableExpressionOperation::Constant(value) => {
            if value.value_type() != &node.value_type {
                return Err(Refusal::InvalidProgram);
            }
            let conduit_core::StructuredInfoValueShape::Leaf(bytes) = value.shape() else {
                return Err(Refusal::InvalidProgram);
            };
            PreparedOperation::Literal(bytes.to_vec())
        }
        PortableExpressionOperation::Input => PreparedOperation::Input,
        PortableExpressionOperation::Literal(literal) => PreparedOperation::Literal(
            crate::expression_evaluate::literal_primitive_bytes(&node.value_type, literal)?,
        ),
        PortableExpressionOperation::CanonicalLiteral(encoded) => {
            crate::expression_program::validate_capsule_literal(&node.value_type, encoded)
                .map_err(|_| Refusal::InvalidProgram)?;
            PreparedOperation::Literal(encoded.clone())
        }
        PortableExpressionOperation::Unary { operator, operand } => PreparedOperation::Unary {
            operator: *operator,
            operand: Box::new(child(operand)?),
        },
        PortableExpressionOperation::Binary {
            operator,
            left,
            right,
            ..
        } if matches!(
            operator,
            BinaryOperator::Add
                | BinaryOperator::Subtract
                | BinaryOperator::Multiply
                | BinaryOperator::Divide
                | BinaryOperator::Remainder
        ) && [left.as_ref(), right.as_ref()].iter().any(|node| {
            leaf_info_kind(&node.value_type).is_ok_and(crate::expression_quantity::is_quantity)
        }) =>
        {
            PreparedOperation::QuantityBinary {
                profile: prepared_input.quantity_profile(),
                operator: *operator,
                left: Box::new(child(left)?),
                right: Box::new(child(right)?),
                output: vec![0; prepared_input.quantity_profile().maximum_encoded_bytes()],
            }
        }
        PortableExpressionOperation::Binary {
            operator,
            left,
            right,
            ..
        } if kind == PrimitiveInfoKind::MathematicalValue
            && matches!(
                operator,
                BinaryOperator::Add
                    | BinaryOperator::Subtract
                    | BinaryOperator::Multiply
                    | BinaryOperator::Divide
            ) =>
        {
            // Only direct arithmetic children can inherit this writer. Other
            // operations prepare their own independent subexpressions as usual.
            let writer = match inherited {
                Some(_) => None,
                None => Some(Box::new(
                    crate::mathematical_value::PreparedArithmetic::new()?,
                )),
            };
            let child = |node| {
                prepare_with_writer(
                    node,
                    input_type,
                    prepared_input,
                    locals,
                    writer.as_deref().or(inherited),
                )
            };
            PreparedOperation::MathematicalBinary {
                binary: evaluate::MathematicalBinary {
                    operator: *operator,
                    left: Box::new(child(left)?),
                    right: Box::new(child(right)?),
                    output: vec![0; conduit_core::MATHEMATICAL_VALUE_MAX_ENCODED_BYTES],
                },
                writer,
            }
        }
        PortableExpressionOperation::Binary {
            operator,
            proven,
            left,
            right,
        } if leaf_kind(&left.value_type).is_ok() => PreparedOperation::Binary {
            operator: *operator,
            proven: *proven && matches!(prepared_input.arithmetic(), IntegerArithmetic::HonorProof),
            left: Box::new(child(left)?),
            right: Box::new(child(right)?),
        },
        PortableExpressionOperation::Binary {
            operator,
            left,
            right,
            ..
        } => equality::binary(*operator, kind, left, right, input_type, prepared_input)?,
        PortableExpressionOperation::Match { scrutinee, arms } => {
            PreparedOperation::Match(Box::new(matching::PreparedMatch::new(
                scrutinee,
                arms,
                &node.value_type,
                input_type,
                prepared_input,
                locals,
            )?))
        }
        PortableExpressionOperation::Binding { initializer, body } => {
            if locals.len() >= conduit_core::MAXIMUM_STRUCTURED_INFO_DEPTH
                || !primitive::supports_inline_local(leaf_kind(&initializer.value_type)?)
                || body.value_type != node.value_type
            {
                return Err(Refusal::InvalidProgram);
            }
            let mut nested = locals.to_vec();
            nested.push(initializer.value_type.clone());
            PreparedOperation::Binding {
                initializer: Box::new(child(initializer)?),
                body: Box::new(prepare_scoped(body, input_type, prepared_input, &nested)?),
            }
        }
        PortableExpressionOperation::Local(index) => {
            if locals.get(usize::from(*index)) != Some(&node.value_type) {
                return Err(Refusal::InvalidProgram);
            }
            PreparedOperation::Local(*index)
        }
        PortableExpressionOperation::Conditional {
            condition,
            when_true,
            when_false,
        } => PreparedOperation::Conditional {
            condition: Box::new(child(condition)?),
            when_true: Box::new(child(when_true)?),
            when_false: Box::new(child(when_false)?),
        },
        PortableExpressionOperation::SemanticCall { kind, arguments }
            if kind == crate::expression_square_root::CALL =>
        {
            square_root::prepare(node, arguments, input_type, prepared_input, locals)?
        }
        PortableExpressionOperation::SemanticCall { kind, arguments }
            if crate::expression_inverse_trigonometry::function(kind).is_some() =>
        {
            inverse_trigonometry::prepare(node, kind, arguments, input_type, prepared_input)?
        }
        PortableExpressionOperation::SemanticCall { kind, arguments }
            if kind == crate::expression_angle_reference::CALL =>
        {
            angle_reference::prepare(node, arguments, input_type, prepared_input)?
        }
        PortableExpressionOperation::SemanticCall { kind, arguments }
            if crate::expression_trigonometry::function(kind).is_some() =>
        {
            trigonometry::prepare(node, kind, arguments, input_type, prepared_input)?
        }
        PortableExpressionOperation::SemanticCall { kind, arguments }
            if kind == "text/material" =>
        {
            text_material::prepare(node, arguments, input_type, prepared_input)?
        }
        PortableExpressionOperation::SemanticCall {
            kind: call,
            arguments,
        } if crate::expression_float::FiniteFloatCall::from_name(call).is_some() => {
            let call = crate::expression_float::FiniteFloatCall::from_name(call)
                .ok_or(Refusal::InvalidProgram)?;
            let [argument] = arguments.as_slice() else {
                return Err(Refusal::InvalidProgram);
            };
            let operand = child(argument)?;
            if kind != PrimitiveInfoKind::F64 || kind_name(operand.kind) != call.source_kind() {
                return Err(Refusal::InvalidProgram);
            }
            PreparedOperation::FiniteFloat {
                call,
                operand: Box::new(operand),
            }
        }
        PortableExpressionOperation::SemanticCall {
            kind: call,
            arguments,
        } if crate::expression_semantic_call::integer_widening_target(call).is_some() => {
            let [argument] = arguments.as_slice() else {
                return Err(Refusal::InvalidProgram);
            };
            let operand = child(argument)?;
            if call != kind_name(kind)
                || !crate::expression_semantic_call::is_strict_widening(
                    kind_name(operand.kind),
                    call,
                )
            {
                return Err(Refusal::InvalidProgram);
            }
            PreparedOperation::Widen(Box::new(operand))
        }
        PortableExpressionOperation::SemanticCall {
            kind: call,
            arguments,
        } if matches!(
            call.as_str(),
            "variant/is" | "variant/tag" | "sequence/length"
        ) =>
        {
            let expected = match call.as_str() {
                "variant/is" => PrimitiveInfoKind::Bool,
                "variant/tag" => PrimitiveInfoKind::Text,
                _ => PrimitiveInfoKind::U64,
            };
            if kind != expected {
                return Err(Refusal::InvalidProgram);
            }
            PreparedOperation::Inspection(inspection::PreparedInspection::new(
                call,
                arguments,
                input_type,
                prepared_input,
            )?)
        }
        PortableExpressionOperation::SemanticCall {
            kind: call,
            arguments,
        } if matches!(call.as_str(), "bytes/length" | "bytes/at" | "bytes/window") => {
            let expected = if call == "bytes/window" {
                PrimitiveInfoKind::Bytes
            } else if call == "bytes/at" {
                PrimitiveInfoKind::U8
            } else {
                PrimitiveInfoKind::U64
            };
            if kind != expected {
                return Err(Refusal::InvalidProgram);
            }
            PreparedOperation::Bytes(byte_observation::PreparedByteObservation::new(
                call,
                arguments,
                input_type,
                prepared_input,
            )?)
        }
        PortableExpressionOperation::SemanticCall { kind: call, .. } if call == "sequence/at" => {
            PreparedOperation::SequenceSelection(Box::new(
                sequence_selection::PreparedSequenceSelection::new(
                    node,
                    input_type,
                    prepared_input,
                )?,
            ))
        }
        PortableExpressionOperation::Projection { .. } => PreparedOperation::Projection(Box::new(
            member_selection::prepare(node, input_type, prepared_input)?,
        )),
        _ => {
            return Err(Refusal::UnsupportedType(
                "structured expression runtime".into(),
            ));
        }
    };
    Ok(PreparedNode {
        quantity_profile: prepared_input.quantity_profile(),
        kind,
        info_kind: prepare_info_kind(&node.value_type)?,
        operation,
    })
}
