//! Evaluation borrows admitted input and prepared result storage.
use super::*;

pub(super) fn evaluate_node<'a>(
    node: &'a mut PreparedNode,
    input: &'a [u8],
    input_kind: Option<PrimitiveInfoKind>,
) -> Result<PrimitiveValue<'a>, Refusal> {
    evaluate_scoped(node, input, input_kind, None)
}

// Fixed-width locals are copied inline. A borrowed expression result can only
// point into its node or input, never into the invocation's lexical stack.
pub(super) struct Local<'a> {
    parent: Option<&'a Local<'a>>,
    index: u16,
    value: PrimitiveValue<'static>,
}

impl<'a> Local<'a> {
    pub(super) fn new(
        parent: Option<&'a Self>,
        kind: PrimitiveInfoKind,
        bytes: &[u8],
    ) -> Result<Self, Refusal> {
        Ok(Self {
            parent,
            index: parent.map_or(0, |local| local.index + 1),
            value: PrimitiveValue::new(kind, bytes)?,
        })
    }
}

pub(super) fn evaluate_scoped<'a>(
    node: &'a mut PreparedNode,
    input: &'a [u8],
    input_kind: Option<PrimitiveInfoKind>,
    locals: Option<&Local<'_>>,
) -> Result<PrimitiveValue<'a>, Refusal> {
    let expected = node.kind;
    let value = match &mut node.operation {
        PreparedOperation::SquareRoot {
            argument,
            writer,
            output,
        } => {
            let value = evaluate_scoped(argument, input, input_kind, locals)?;
            let n = writer.encode(value.as_slice(), output)?;
            PrimitiveValue::borrowed(expected, &output[..n])?
        }
        PreparedOperation::InverseTrigonometry {
            function,
            left,
            right,
            output,
        } => {
            let a = evaluate_scoped(left, input, input_kind, locals)?;
            let b = right
                .as_mut()
                .map(|b| evaluate_scoped(b, input, input_kind, locals))
                .transpose()?;
            let n = crate::expression_inverse_trigonometry::encode(
                *function,
                a.as_slice(),
                b.as_ref().map(|v| v.as_slice()),
                output,
            )?;
            PrimitiveValue::borrowed(expected, &output[..n])?
        }
        PreparedOperation::AngleReference { argument, output } => {
            let value = evaluate_scoped(argument, input, input_kind, locals)?;
            let length = crate::expression_angle_reference::encode(value.as_slice(), output)?;
            PrimitiveValue::borrowed(expected, &output[..length])?
        }
        PreparedOperation::Trigonometry {
            function,
            argument,
            output,
        } => {
            let value = evaluate_scoped(argument, input, input_kind, locals)?;
            let length =
                crate::expression_trigonometry::encode(*function, value.as_slice(), output)?;
            PrimitiveValue::borrowed(expected, &output[..length])?
        }
        PreparedOperation::QuantityBinary {
            profile,
            operator,
            left,
            right,
            output,
        } => {
            let left = evaluate_scoped(left, input, input_kind, locals)?;
            let right = evaluate_scoped(right, input, input_kind, locals)?;
            let length = crate::expression_quantity::evaluate_into(
                *operator,
                kind_name(left.kind),
                kind_name(right.kind),
                left.as_slice(),
                right.as_slice(),
                crate::expression_quantity::Output {
                    profile: *profile,
                    bytes: output,
                },
            )?;
            PrimitiveValue::borrowed(expected, &output[..length])?
        }
        PreparedOperation::MathematicalBinary { writer, binary } => {
            let writer = writer.as_deref_mut().ok_or(Refusal::InvalidProgram)?;
            binary.evaluate(writer, input, input_kind, locals)?
        }
        PreparedOperation::Equality(equality) => equality.evaluate(input)?,
        PreparedOperation::Input => {
            if Some(expected) != input_kind {
                return Err(Refusal::InvalidProgram);
            }
            PrimitiveValue::borrowed(expected, input)?
        }
        PreparedOperation::Literal(encoded) => PrimitiveValue::borrowed(expected, encoded)?,
        PreparedOperation::Unary { operator, operand } => {
            let operand = evaluate_scoped(operand, input, input_kind, locals)?;
            evaluate_unary(*operator, expected, &operand)?
        }
        PreparedOperation::Binary {
            operator,
            proven,
            left,
            right,
        } => {
            let left = evaluate_scoped(left, input, input_kind, locals)?;
            let right = evaluate_scoped(right, input, input_kind, locals)?;
            evaluate_binary(*operator, *proven, expected, &left, &right)?
        }
        PreparedOperation::Match(selection) => {
            PrimitiveValue::borrowed(expected, selection.evaluate(input, locals)?)?
        }
        PreparedOperation::Binding { initializer, body } => {
            let initial = evaluate_scoped(initializer, input, input_kind, locals)?;
            let local = Local::new(locals, initial.kind, initial.as_slice())?;
            evaluate_scoped(body, input, input_kind, Some(&local))?
        }
        PreparedOperation::Local(index) => {
            let mut next = locals;
            loop {
                let local = next.ok_or(Refusal::InvalidProgram)?;
                if local.index == *index {
                    break PrimitiveValue::new(local.value.kind, local.value.as_slice())?;
                }
                next = local.parent;
            }
        }
        PreparedOperation::Conditional {
            condition,
            when_true,
            when_false,
        } => {
            let condition = evaluate_scoped(condition, input, input_kind, locals)?;
            let selected = if decode_bool(&condition)? {
                when_true
            } else {
                when_false
            };
            evaluate_scoped(selected, input, input_kind, locals)?
        }
        PreparedOperation::TextMaterial(operand) => {
            evaluate_scoped(operand, input, input_kind, locals)?
        }
        PreparedOperation::FiniteFloat { call, operand } => {
            let value = evaluate_scoped(operand, input, input_kind, locals)?;
            let encoded = call.evaluate(value.as_slice()).ok_or(Refusal::Arithmetic)?;
            PrimitiveValue::new(expected, &encoded)?
        }
        PreparedOperation::Widen(operand) => {
            let operand = evaluate_scoped(operand, input, input_kind, locals)?;
            primitive::evaluate_widen(expected, &operand)?
        }
        PreparedOperation::Inspection(inspection) => inspection.evaluate(input)?,
        PreparedOperation::Bytes(observation) => observation.evaluate(input, input_kind)?,
        PreparedOperation::SequenceSelection(selection) => {
            PrimitiveValue::borrowed(expected, selection.evaluate(input)?)?
        }
        PreparedOperation::Projection(projection) => {
            PrimitiveValue::borrowed(expected, projection.evaluate(input)?)?
        }
    };
    validate(value, expected, &node.info_kind, node.quantity_profile)
}

fn validate<'a>(
    value: PrimitiveValue<'a>,
    expected: PrimitiveInfoKind,
    info_kind: &str,
    profile: conduit_core::QuantityValueProfile,
) -> Result<PrimitiveValue<'a>, Refusal> {
    if value.kind != expected {
        return Err(Refusal::InvalidProgram);
    }
    quantity_profile::validate_input(info_kind, value.as_slice(), profile)
        .map_err(|_| Refusal::InvalidProgram)?;
    Ok(value)
}

pub(super) struct MathematicalBinary {
    pub(super) operator: BinaryOperator,
    pub(super) left: Box<PreparedNode>,
    pub(super) right: Box<PreparedNode>,
    pub(super) output: Vec<u8>,
}

impl MathematicalBinary {
    // Keep scratch out of ordinary primitive recursion. The short exclusive
    // borrow cannot escape: symbolic encoding resets the builder and copies
    // into each node's own output before its sibling runs.
    fn evaluate<'a>(
        &'a mut self,
        writer: &mut crate::mathematical_value::PreparedArithmetic,
        input: &'a [u8],
        input_kind: Option<PrimitiveInfoKind>,
        locals: Option<&Local<'_>>,
    ) -> Result<PrimitiveValue<'a>, Refusal> {
        let mut operand = |node: &'a mut PreparedNode| match node {
            PreparedNode {
                operation:
                    PreparedOperation::MathematicalBinary {
                        writer: None,
                        binary,
                    },
                kind,
                info_kind,
                quantity_profile,
            } => {
                let value = binary.evaluate(writer, input, input_kind, locals)?;
                validate(value, *kind, info_kind, *quantity_profile)
            }
            other => evaluate_scoped(other, input, input_kind, locals),
        };
        let left = operand(&mut self.left)?;
        let right = operand(&mut self.right)?;
        let n = writer.encode(
            self.operator,
            left.as_slice(),
            right.as_slice(),
            &mut self.output,
        )?;
        PrimitiveValue::borrowed(PrimitiveInfoKind::MathematicalValue, &self.output[..n])
    }
}

/// One immutable invocation input shared by its prepared constructor children.
#[derive(Clone, Copy)]
pub(super) struct InvocationInput<'a> {
    bytes: &'a [u8],
    validated_type: Option<&'a [u8]>,
}

impl<'a> InvocationInput<'a> {
    pub(super) fn bytes(self) -> &'a [u8] {
        self.bytes
    }
}

impl PreparedPortableExpressionEvaluator {
    pub fn evaluate(&mut self, input: &[u8]) -> Result<&[u8], Refusal> {
        self.evaluate_scoped(input, None)
    }

    pub(super) fn evaluate_scoped(
        &mut self,
        input: &[u8],
        locals: Option<&Local<'_>>,
    ) -> Result<&[u8], Refusal> {
        self.evaluate_invocation(
            InvocationInput {
                bytes: input,
                validated_type: None,
            },
            locals,
        )
    }

    pub(super) fn evaluate_invocation(
        &mut self,
        mut invocation: InvocationInput<'_>,
        locals: Option<&Local<'_>>,
    ) -> Result<&[u8], Refusal> {
        let input = invocation.bytes();
        if let Some(contract) = &self.input_value_contract {
            contract
                .validate(input)
                .map_err(Refusal::InputValueConstraint)?;
        }
        if self
            .input_maximum_bytes
            .is_some_and(|maximum| input.len() > maximum as usize)
        {
            return Err(Refusal::InvalidInput);
        }
        let mut primitive_bytes = input;
        let primitive_input = match &self.input {
            PreparedInput::ResourceReference(..) => {
                resource_reference::validate(input)?;
                None
            }
            PreparedInput::Primitive {
                kind,
                info_kind,
                nominal_type,
                ..
            } => {
                if let Some(expected) = nominal_type {
                    primitive_bytes = nominal::input_payload(input, expected)?;
                }
                quantity_profile::validate_input(
                    info_kind,
                    primitive_bytes,
                    self.input.quantity_profile(),
                )?;
                Some(*kind)
            }
            PreparedInput::Structured(schema, ..) => {
                // Children see the same immutable bytes. Only share a successful
                // validation with children expecting the exact same Type.
                if let Some(prefix) = invocation.validated_type {
                    if prefix != schema.type_bytes() {
                        return Err(Refusal::InvalidInput);
                    }
                } else {
                    schema.validate(input).map_err(|_| Refusal::InvalidInput)?;
                    invocation.validated_type = Some(&input[..schema.type_bytes().len()]);
                }
                None
            }
        };
        self.output.clear();
        match &mut self.root {
            PreparedRoot::ResourceReference(root) => root.evaluate(invocation, &mut self.output)?,
            PreparedRoot::Primitive { node, nominal_type } => {
                let value = evaluate_scoped(node, primitive_bytes, primitive_input, locals)?;
                if let Some(value_type) = nominal_type {
                    nominal::append_output(&mut self.output, value_type, &value)?;
                } else {
                    if value.length > self.output.capacity() {
                        return Err(Refusal::InvalidProgram);
                    }
                    self.output.extend_from_slice(value.as_slice());
                }
            }
            PreparedRoot::ScalarTape { tape, nominal_type } => {
                let value = tape.evaluate(primitive_bytes, primitive_input)?;
                if let Some(value_type) = nominal_type {
                    nominal::append_output(&mut self.output, value_type, &value)?;
                } else {
                    if value.length > self.output.capacity() {
                        return Err(Refusal::InvalidProgram);
                    }
                    self.output.extend_from_slice(value.as_slice());
                }
            }
            PreparedRoot::Structured(root) => {
                root.evaluate(invocation, &mut self.output, locals)?
            }
        }
        if let Some(contract) = &self.output_value_contract {
            contract
                .validate(&self.output)
                .map_err(Refusal::OutputValueConstraint)?;
        }
        Ok(&self.output)
    }
}
