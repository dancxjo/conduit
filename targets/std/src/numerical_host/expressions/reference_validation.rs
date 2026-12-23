//! Check type custody throughout the portable program, including unselected arms.
//! Use checked fallback for structural results and for any proof hint.
//! A hint never ends the walk or authorizes omission of a Native witness.
use conduit_core::{StructuredInfoType, StructuredInfoTypeShape as Shape};
use conduit_plot::{
    PortableExpressionNode, PortableExpressionOperation as Op, PortableExpressionProgram,
};

pub(super) fn check(program: &PortableExpressionProgram) -> Result<bool, String> {
    if qualified_identity(program) {
        return Ok(false);
    }
    validate(program, None)
}
pub(super) fn with_roots(
    program: &PortableExpressionProgram,
    doc: &conduit_plot::CheckedSyntaxDocument,
) -> Result<bool, String> {
    validate(program, Some(doc))
}
type Owners<'a> = Option<&'a conduit_plot::CheckedSyntaxDocument>;
fn validate(program: &PortableExpressionProgram, owners: Owners<'_>) -> Result<bool, String> {
    ty(&program.input_type, owners)?;
    ty(&program.output_type, owners)?;
    let mut checked = matches!(
        program.output_type.shape(),
        Shape::Record { .. }
            | Shape::Variant { .. }
            | Shape::Collection { .. }
            | Shape::Sequence { .. }
    );
    node(&program.root, &mut checked, owners)?;
    Ok(checked)
}
fn ty(value: &StructuredInfoType, owners: Owners<'_>) -> Result<(), String> {
    if owners.is_some_and(|doc| doc.native_types.iter().any(|t| &t.value_type == value)) {
        return Ok(());
    }
    if conduit_plot::native_record_requires_witness(value) {
        return Err("std/source-expression/native-law-witness-unavailable@1".into());
    }
    match value.shape() {
        Shape::Leaf(_) => Ok(()),
        Shape::Nominal { .. } => {
            Err("std/source-expression/native-law-witness-unavailable@1".into())
        }
        Shape::Record { fields, .. } => fields
            .iter()
            .try_for_each(|field| ty(field.value_type(), owners)),
        Shape::Variant { cases, .. } => cases
            .iter()
            .try_for_each(|case| ty(case.payload_type(), owners)),
        Shape::Collection { element, .. } | Shape::Sequence { element, .. } => ty(element, owners),
    }
}
fn node(
    value: &PortableExpressionNode,
    checked: &mut bool,
    owners: Owners<'_>,
) -> Result<(), String> {
    ty(&value.value_type, owners)?;
    match &value.operation {
        Op::Match { scrutinee, arms } => {
            node(scrutinee, checked, owners)?;
            arms.iter()
                .try_for_each(|(_, body)| node(body, checked, owners))
        }
        Op::Binding { initializer, body } => {
            node(initializer, checked, owners)?;
            node(body, checked, owners)
        }
        Op::Input | Op::Local(_) | Op::Literal(_) | Op::CanonicalLiteral(_) | Op::Constant(_) => {
            Ok(())
        }
        Op::QualifiedQuantity { .. } => {
            Err("std/source-expression/qualified-computation-witness-unavailable@1".into())
        }
        Op::ValueContract { value, .. }
        | Op::Projection { value, .. }
        | Op::Unary { operand: value, .. }
        | Op::Variant { payload: value, .. } => node(value, checked, owners),
        Op::Binary {
            proven,
            left,
            right,
            ..
        } => {
            *checked |= *proven;
            node(left, checked, owners)?;
            node(right, checked, owners)
        }
        Op::Conditional {
            condition,
            when_true,
            when_false,
        } => {
            node(condition, checked, owners)?;
            node(when_true, checked, owners)?;
            node(when_false, checked, owners)
        }
        Op::Tuple(values)
        | Op::Collection(values)
        | Op::SemanticCall {
            arguments: values, ..
        } => values.iter().try_for_each(|v| node(v, checked, owners)),
        Op::Record(fields) => fields
            .iter()
            .try_for_each(|(_, value)| node(value, checked, owners)),
    }
}

/// An exact evidence pass-through has its own prepared verifier on both
/// boundaries. Neither a naked NearQuantity record nor a computation qualifies.
fn qualified_identity(program: &PortableExpressionProgram) -> bool {
    let Op::ValueContract {
        input: Some(input),
        output: Some(output),
        value,
    } = &program.root.operation
    else {
        return false;
    };
    if !matches!(value.operation, Op::Input)
        || program.input_type != program.output_type
        || program.root.value_type != program.input_type
        || value.value_type != program.input_type
    {
        return false;
    }
    let [conduit_core::ValueConstraint::NearQuantity { schema: from, .. }] =
        input.constraints.as_slice()
    else {
        return false;
    };
    let [conduit_core::ValueConstraint::NearQuantity { schema: to, .. }] =
        output.constraints.as_slice()
    else {
        return false;
    };
    from == to
        && program.input_type == conduit_semantic_catalog::near_quantity_type()
        && program
            .input_type
            .canonical_bytes()
            .is_ok_and(|bytes| &bytes == from)
}
