//! Convert one checked syntax tree into the existing typed program nodes.
use super::*;

pub(super) fn node(
    syntax: &ExpressionSyntax,
    checked: &CheckedExpression,
) -> Result<PortableExpressionNode, PortableExpressionProgramRefusal> {
    lower(syntax, checked, &mut Vec::new())
}

fn lower<'a>(
    syntax: &'a ExpressionSyntax,
    checked: &CheckedExpression,
    locals: &mut Vec<&'a str>,
) -> Result<PortableExpressionNode, PortableExpressionProgramRefusal> {
    let value_type = checked
        .node_types
        .iter()
        .find(|node| same_span(node.span, syntax.span()))
        .ok_or(PortableExpressionProgramRefusal::MissingCheckedNodeType)?
        .value_type
        .structured_info_type_with(&checked.semantic_structures)?;
    let operation = match syntax {
        ExpressionSyntax::TypedGlyphLiteral(literal) => {
            let value = checked
                .glyph_values
                .resolve(literal)
                .and_then(crate::CanonicalStructuredStartupValue::try_concrete)
                .ok_or(PortableExpressionProgramRefusal::MissingCheckedNodeType)?;
            if value.value_type() != &value_type {
                return Err(PortableExpressionProgramRefusal::MalformedEncoding);
            }
            PortableExpressionOperation::Constant(value)
        }
        ExpressionSyntax::Input(_) => PortableExpressionOperation::Input,
        ExpressionSyntax::Atomic(value) => {
            if let Some(index) = locals.iter().rposition(|name| *name == value.text) {
                PortableExpressionOperation::Local(index as u16)
            } else if let Some(constant) = checked.immutable_constants.get(&value.text) {
                if constant.value_type() != &value_type {
                    return Err(PortableExpressionProgramRefusal::MalformedEncoding);
                }
                PortableExpressionOperation::Constant(constant.clone())
            } else if let Some(bytes) = checked
                .canonical_literals
                .get(&(value.span.start, value.span.end))
            {
                PortableExpressionOperation::CanonicalLiteral(bytes.clone())
            } else {
                PortableExpressionOperation::Literal(value.text.clone())
            }
        }
        ExpressionSyntax::Projection { value, member, .. }
            if matches!(
                value_type.shape(),
                conduit_core::StructuredInfoTypeShape::Variant { .. }
            ) && matches!(value.as_ref(), ExpressionSyntax::Atomic(_))
                && !checked
                    .node_types
                    .iter()
                    .any(|node| same_span(node.span, value.span())) =>
        {
            let ExpressionProjection::Field(case) = member else {
                return Err(PortableExpressionProgramRefusal::InvalidTupleIndex);
            };
            PortableExpressionOperation::Literal(case.text.clone())
        }
        ExpressionSyntax::Projection { value, member, .. } => {
            PortableExpressionOperation::Projection {
                value: Box::new(lower(value, checked, locals)?),
                member: match member {
                    ExpressionProjection::Field(field) => {
                        PortableExpressionProjection::Field(field.text.clone())
                    }
                    ExpressionProjection::TupleIndex(index) => {
                        PortableExpressionProjection::TupleIndex(
                            index
                                .text
                                .parse()
                                .map_err(|_| PortableExpressionProgramRefusal::InvalidTupleIndex)?,
                        )
                    }
                },
            }
        }
        ExpressionSyntax::Unary {
            operator, operand, ..
        } => PortableExpressionOperation::Unary {
            operator: *operator,
            operand: Box::new(lower(operand, checked, locals)?),
        },
        ExpressionSyntax::Binary {
            operator,
            left,
            right,
            ..
        } => PortableExpressionOperation::Binary {
            operator: *operator,
            proven: checked
                .proven_arithmetic
                .contains(&(syntax.span().start, syntax.span().end)),
            left: Box::new(lower(left, checked, locals)?),
            right: Box::new(lower(right, checked, locals)?),
        },
        ExpressionSyntax::Match {
            scrutinee, arms, ..
        } => PortableExpressionOperation::Match {
            scrutinee: Box::new(lower(scrutinee, checked, locals)?),
            arms: arms
                .iter()
                .map(|arm| Ok((arm.case.text.clone(), lower(&arm.body, checked, locals)?)))
                .collect::<Result<_, PortableExpressionProgramRefusal>>()?,
        },
        ExpressionSyntax::Binding {
            name,
            initializer,
            body,
            ..
        } => {
            let initializer = Box::new(lower(initializer, checked, locals)?);
            locals.push(&name.text);
            let body = lower(body, checked, locals);
            locals.pop();
            PortableExpressionOperation::Binding {
                initializer,
                body: Box::new(body?),
            }
        }
        ExpressionSyntax::Conditional {
            condition,
            when_true,
            when_false,
            ..
        } => PortableExpressionOperation::Conditional {
            condition: Box::new(lower(condition, checked, locals)?),
            when_true: Box::new(lower(when_true, checked, locals)?),
            when_false: Box::new(lower(when_false, checked, locals)?),
        },
        ExpressionSyntax::Tuple { values, .. } => PortableExpressionOperation::Tuple(
            values
                .iter()
                .map(|value| lower(value, checked, locals))
                .collect::<Result<_, _>>()?,
        ),
        ExpressionSyntax::Record { fields, .. } => PortableExpressionOperation::Record(
            fields
                .iter()
                .map(|field| {
                    Ok((
                        field.name.text.clone(),
                        lower(&field.value, checked, locals)?,
                    ))
                })
                .collect::<Result<_, PortableExpressionProgramRefusal>>()?,
        ),
        ExpressionSyntax::Collection { values, .. } => PortableExpressionOperation::Collection(
            values
                .iter()
                .map(|value| lower(value, checked, locals))
                .collect::<Result<_, _>>()?,
        ),
        ExpressionSyntax::Variant { tag, payload, .. } => PortableExpressionOperation::Variant {
            tag: tag.text.rsplit('.').next().expect("checked tag").into(),
            payload: Box::new(lower(payload, checked, locals)?),
        },
        ExpressionSyntax::SemanticCall {
            kind, arguments, ..
        } => PortableExpressionOperation::SemanticCall {
            kind: kind.text.clone(),
            arguments: arguments
                .iter()
                .map(|argument| lower(argument, checked, locals))
                .collect::<Result<_, _>>()?,
        },
    };
    Ok(PortableExpressionNode {
        value_type,
        operation,
    })
}

pub(super) fn same_span(left: Span, right: Span) -> bool {
    left.start == right.start && left.end == right.end
}
