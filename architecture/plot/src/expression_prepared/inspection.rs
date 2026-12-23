//! Prepared, allocation-free observations of exact structured expression values.
use super::{
    fixed_projection::GuardedStart, primitive::PrimitiveValue, PreparedInput,
    PreparedPortableExpressionEvaluator, ProgramView, Refusal,
};
use crate::{PortableExpressionNode, PortableExpressionOperation};
use alloc::{boxed::Box, string::String};
use conduit_core::{PrimitiveInfoKind, StructuredInfoType, StructuredInfoTypeShape};

pub(super) struct PreparedInspection {
    source: Source,
    operation: Operation,
}
enum Source {
    Input(Box<GuardedStart>),
    Evaluated(Box<PreparedPortableExpressionEvaluator>),
}
enum Operation {
    VariantIs(String),
    VariantTag,
    Length,
}
impl PreparedInspection {
    pub(super) fn new(
        call: &str,
        arguments: &[PortableExpressionNode],
        input: &StructuredInfoType,
        prepared_input: &PreparedInput,
    ) -> Result<Self, Refusal> {
        let source = arguments.first().ok_or(Refusal::InvalidProgram)?;
        let operation = match call {
            "variant/is" => {
                let [source, case] = arguments else {
                    return Err(Refusal::InvalidProgram);
                };
                let StructuredInfoTypeShape::Variant { cases, .. } = source.value_type.shape()
                else {
                    return Err(Refusal::InvalidProgram);
                };
                if case.value_type
                    != StructuredInfoType::leaf(conduit_core::kind_id(conduit_core::TEXT_INFO_ID))
                        .map_err(|_| Refusal::InvalidProgram)?
                {
                    return Err(Refusal::InvalidProgram);
                }
                let PortableExpressionOperation::Literal(literal) = &case.operation else {
                    return Err(Refusal::InvalidProgram);
                };
                let case =
                    crate::text_value::parse_quoted_text(literal).ok_or(Refusal::InvalidProgram)?;
                if !cases.iter().any(|candidate| candidate.tag() == case) {
                    return Err(Refusal::InvalidProgram);
                }
                Operation::VariantIs(case)
            }
            "variant/tag"
                if arguments.len() == 1
                    && matches!(
                        source.value_type.shape(),
                        StructuredInfoTypeShape::Variant { .. }
                    ) =>
            {
                Operation::VariantTag
            }
            "sequence/length"
                if arguments.len() == 1
                    && crate::expression_semantic_call::collection_element(&source.value_type)
                        .is_some() =>
            {
                Operation::Length
            }
            _ => return Err(Refusal::InvalidProgram),
        };
        let program = ProgramView {
            input_maximum_bytes: prepared_input.maximum_bytes(),
            input_type: input,
            output_type: &source.value_type,
            root: source,
        };
        // Preserve ordinary source checks even when no intermediate output
        // needs to be materialized. Only direct, exact input paths qualify.
        let evaluator =
            PreparedPortableExpressionEvaluator::prepare(program, prepared_input.clone())?;
        let location = match prepared_input {
            PreparedInput::Structured(schema, ..) => {
                GuardedStart::prepare(input, source, schema.type_bytes().len())
            }
            _ => None,
        };
        let source = match location {
            Some(path) => Source::Input(Box::new(path)),
            None => Source::Evaluated(Box::new(evaluator)),
        };
        Ok(Self { source, operation })
    }
    pub(super) fn evaluate<'a>(
        &'a mut self,
        input: &'a [u8],
    ) -> Result<PrimitiveValue<'a>, Refusal> {
        let node = match &mut self.source {
            Source::Input(path) => path.suffix(input).ok_or(Refusal::InvalidInput)?,
            Source::Evaluated(source) => {
                conduit_core::validate_canonical_structured_value(source.evaluate(input)?)
                    .map_err(|_| Refusal::InvalidInput)?
                    .value_node()
            }
        };
        // Both paths have already validated the complete value, including
        // unobserved payloads. Read only the selected header from its suffix.
        let [kind, a, b, c, d, payload @ ..] = node else {
            return Err(Refusal::InvalidInput);
        };
        let length = u32::from_le_bytes([*a, *b, *c, *d]);
        match (&self.operation, *kind) {
            (Operation::Length, 1) => {
                PrimitiveValue::new(PrimitiveInfoKind::U64, &u64::from(length).to_le_bytes())
            }
            (Operation::VariantIs(wanted), 3) => {
                let tag = payload
                    .get(..length as usize)
                    .ok_or(Refusal::InvalidInput)?;
                PrimitiveValue::new(
                    PrimitiveInfoKind::Bool,
                    &[u8::from(tag == wanted.as_bytes())],
                )
            }
            (Operation::VariantTag, 3) => PrimitiveValue::borrowed(
                PrimitiveInfoKind::Text,
                payload
                    .get(..length as usize)
                    .ok_or(Refusal::InvalidInput)?,
            ),
            _ => Err(Refusal::InvalidInput),
        }
    }
}
