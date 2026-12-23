//! Check type custody throughout the portable program, including unselected arms.
//! Use checked fallback for structural results and for any proof hint.
//! A hint never ends the walk or authorizes omission of a Native witness.
use conduit_core::{StructuredInfoType, StructuredInfoTypeShape as Shape};
use conduit_plot::{
    PortableExpressionNode, PortableExpressionOperation as Op, PortableExpressionProgram,
};

pub(super) fn check(program: &PortableExpressionProgram) -> Result<bool, String> {
    ty(&program.input_type)?;
    ty(&program.output_type)?;
    let mut checked = matches!(
        program.output_type.shape(),
        Shape::Record { .. }
            | Shape::Variant { .. }
            | Shape::Collection { .. }
            | Shape::Sequence { .. }
    );
    node(&program.root, &mut checked)?;
    Ok(checked)
}
fn ty(value: &StructuredInfoType) -> Result<(), String> {
    if conduit_plot::native_record_requires_witness(value) {
        return Err("std/source-expression/native-law-witness-unavailable@1".into());
    }
    match value.shape() {
        Shape::Leaf(_) => Ok(()),
        Shape::Nominal { .. } => {
            Err("std/source-expression/native-law-witness-unavailable@1".into())
        }
        Shape::Record { fields, .. } => fields.iter().try_for_each(|field| ty(field.value_type())),
        Shape::Variant { cases, .. } => cases.iter().try_for_each(|case| ty(case.payload_type())),
        Shape::Collection { element, .. } | Shape::Sequence { element, .. } => ty(element),
    }
}
fn node(value: &PortableExpressionNode, checked: &mut bool) -> Result<(), String> {
    ty(&value.value_type)?;
    match &value.operation {
        Op::Match { scrutinee, arms } => {
            node(scrutinee, checked)?;
            arms.iter().try_for_each(|(_, body)| node(body, checked))
        }
        Op::Binding { initializer, body } => {
            node(initializer, checked)?;
            node(body, checked)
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
        | Op::Variant { payload: value, .. } => node(value, checked),
        Op::Binary {
            proven,
            left,
            right,
            ..
        } => {
            *checked |= *proven;
            node(left, checked)?;
            node(right, checked)
        }
        Op::Conditional {
            condition,
            when_true,
            when_false,
        } => {
            node(condition, checked)?;
            node(when_true, checked)?;
            node(when_false, checked)
        }
        Op::Tuple(values)
        | Op::Collection(values)
        | Op::SemanticCall {
            arguments: values, ..
        } => values.iter().try_for_each(|v| node(v, checked)),
        Op::Record(fields) => fields
            .iter()
            .try_for_each(|(_, value)| node(value, checked)),
    }
}
