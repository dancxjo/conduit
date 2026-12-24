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
    // New primitive Text output has no Native output guard. Only allow
    // witness-bearing values that are borrowed from the already guarded input.
    // Constructing an unguarded temporary Native value and inspecting it must
    // not become legal merely because the final output is Text.
    let read_only_native = owners.is_some()
        && matches!(program.output_type.shape(), Shape::Leaf(kind)
            if kind.as_str() == conduit_core::TEXT_INFO_ID);
    node(&program.root, &mut checked, owners, read_only_native)?;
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
fn from_guarded_input(value: &PortableExpressionNode) -> bool {
    match &value.operation {
        Op::Input => true,
        // Projection is checked by the evaluator against the exact selected
        // member's representation. A contract only checks bytes and returns
        // the same value; also require the same node type here.
        Op::Projection { value, .. } => from_guarded_input(value),
        Op::ValueContract { value: inner, .. } => {
            value.value_type == inner.value_type && from_guarded_input(inner)
        }
        _ => false,
    }
}

fn node(
    value: &PortableExpressionNode,
    checked: &mut bool,
    owners: Owners<'_>,
    read_only_native: bool,
) -> Result<(), String> {
    ty(&value.value_type, owners)?;
    if read_only_native && ty(&value.value_type, None).is_err() && !from_guarded_input(value) {
        return Err("std/source-expression/unguarded-native-intermediate@1".into());
    }
    match &value.operation {
        Op::Match { scrutinee, arms } => {
            node(scrutinee, checked, owners, read_only_native)?;
            arms.iter()
                .try_for_each(|(_, body)| node(body, checked, owners, read_only_native))
        }
        Op::Binding { initializer, body } => {
            node(initializer, checked, owners, read_only_native)?;
            node(body, checked, owners, read_only_native)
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
        | Op::Variant { payload: value, .. } => node(value, checked, owners, read_only_native),
        Op::Binary {
            proven,
            left,
            right,
            ..
        } => {
            *checked |= *proven;
            node(left, checked, owners, read_only_native)?;
            node(right, checked, owners, read_only_native)
        }
        Op::Conditional {
            condition,
            when_true,
            when_false,
        } => {
            node(condition, checked, owners, read_only_native)?;
            node(when_true, checked, owners, read_only_native)?;
            node(when_false, checked, owners, read_only_native)
        }
        Op::Tuple(values)
        | Op::Collection(values)
        | Op::SemanticCall {
            arguments: values, ..
        } => values
            .iter()
            .try_for_each(|v| node(v, checked, owners, read_only_native)),
        Op::Record(fields) => fields
            .iter()
            .try_for_each(|(_, value)| node(value, checked, owners, read_only_native)),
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
