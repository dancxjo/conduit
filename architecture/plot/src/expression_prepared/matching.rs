//! Prepare finite expression alternatives with exact variant selectors.
use super::*;
use alloc::string::String;
use conduit_core::{StructuredInfoType, StructuredInfoTypeShape};

pub(super) struct PreparedMatch {
    scrutinee: PreparedPortableExpressionEvaluator,
    arms: Vec<Arm>,
}

struct Arm {
    tag: String,
    payload_type: Vec<u8>,
    payload: Option<Vec<u8>>,
    evaluator: PreparedPortableExpressionEvaluator,
}

impl PreparedMatch {
    pub(super) fn new(
        scrutinee: &PortableExpressionNode,
        arms: &[(String, PortableExpressionNode)],
        output: &StructuredInfoType,
        input: &StructuredInfoType,
        prepared_input: &PreparedInput,
        locals: &[StructuredInfoType],
    ) -> Result<Self, Refusal> {
        let selectors =
            crate::expression_program::matching::selectors(&scrutinee.value_type, output, arms)
                .map_err(|_| Refusal::InvalidProgram)?;
        let scrutinee = PreparedPortableExpressionEvaluator::prepare_scoped(
            ProgramView {
                input_maximum_bytes: prepared_input.maximum_bytes(),
                input_type: input,
                output_type: &scrutinee.value_type,
                root: scrutinee,
            },
            prepared_input.clone(),
            locals,
        )?;
        let mut arms = arms
            .iter()
            .zip(selectors)
            .map(|((tag, body), selector)| {
                let input_type = selector.output_type();
                let payload_type = input_type
                    .canonical_bytes()
                    .map_err(|_| Refusal::InvalidProgram)?;
                let payload = if matches!(input_type.shape(), StructuredInfoTypeShape::Leaf(_)) {
                    None
                } else {
                    let maximum = maximum_prepared_canonical_value_bytes(input_type)?;
                    Some(Vec::with_capacity(maximum as usize))
                };
                let evaluator = PreparedPortableExpressionEvaluator::prepare_scoped(
                    ProgramView {
                        input_maximum_bytes: None,
                        input_type,
                        output_type: output,
                        root: body,
                    },
                    PreparedInput::for_type(
                        input_type,
                        None,
                        prepared_input.quantity_profile(),
                        prepared_input.arithmetic(),
                    )?,
                    locals,
                )?;
                Ok(Arm {
                    tag: tag.clone(),
                    payload_type,
                    payload,
                    evaluator,
                })
            })
            .collect::<Result<Vec<_>, Refusal>>()?;
        arms.sort_unstable_by(|left, right| left.tag.cmp(&right.tag));
        Ok(Self { scrutinee, arms })
    }

    pub(super) fn evaluate(
        &mut self,
        input: &[u8],
        locals: Option<&Local<'_>>,
    ) -> Result<&[u8], Refusal> {
        let selected = self.scrutinee.evaluate_scoped(input, locals)?;
        let variant = conduit_core::validate_canonical_structured_value(selected)
            .map_err(|_| Refusal::InvalidInput)?;
        let tag = variant.variant_tag().map_err(|_| Refusal::InvalidInput)?;
        let arm = self
            .arms
            .binary_search_by(|arm| arm.tag.as_str().cmp(tag))
            .map_err(|_| Refusal::InvalidProgram)?;
        let arm = &mut self.arms[arm];
        let payload = variant
            .variant_payload(tag)
            .map_err(|_| Refusal::InvalidInput)?
            .ok_or(Refusal::InvalidInput)?;
        let input = if let Some(storage) = &mut arm.payload {
            storage.clear();
            member_selection::append_selected(payload, &arm.payload_type, storage)?;
            storage
        } else {
            member_selection::render_primitive(payload, &arm.payload_type)?
        };
        arm.evaluator.evaluate_scoped(input, locals)
    }
}
