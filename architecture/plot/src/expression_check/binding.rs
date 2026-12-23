//! Exact lexical typing of invocation-local values.
use super::*;

pub(super) fn infer_binding(
    name: &crate::SpannedText,
    initializer: &ExpressionSyntax,
    body: &ExpressionSyntax,
    expected: Option<&CheckedExpressionType>,
    context: &ExpressionTypeContext<'_>,
    node_types: &mut Vec<CheckedExpressionNodeType>,
) -> Result<CheckedExpressionType, ExpressionTypeDiagnostic> {
    if context.immutable_values.contains_key(&name.text) {
        return refuse(name.span, "runtime binding shadows a visible name");
    }
    let initializer_type = infer(initializer, None, context, node_types)?;
    let mut values = context.immutable_values.clone();
    values.insert(name.text.clone(), initializer_type);
    let nested = ExpressionTypeContext {
        immutable_values: &values,
        ..*context
    };
    let result = infer(body, expected, &nested, node_types)?;
    if !references(body, &name.text) {
        return refuse(name.span, "unused runtime binding");
    }
    Ok(result)
}

fn references(syntax: &ExpressionSyntax, name: &str) -> bool {
    use ExpressionSyntax as E;
    match syntax {
        E::Match {
            scrutinee, arms, ..
        } => references(scrutinee, name) || arms.iter().any(|arm| references(&arm.body, name)),
        E::Atomic(value) => value.text == name,
        E::Projection { value, .. }
        | E::Unary { operand: value, .. }
        | E::Variant { payload: value, .. } => references(value, name),
        E::Binary { left, right, .. }
        | E::Binding {
            initializer: left,
            body: right,
            ..
        } => references(left, name) || references(right, name),
        E::Conditional {
            condition,
            when_true,
            when_false,
            ..
        } => {
            references(condition, name)
                || references(when_true, name)
                || references(when_false, name)
        }
        E::Tuple { values, .. }
        | E::Collection { values, .. }
        | E::SemanticCall {
            arguments: values, ..
        } => values.iter().any(|value| references(value, name)),
        E::Record { fields, .. } => fields.iter().any(|field| references(&field.value, name)),
        E::TypedGlyphLiteral(_) | E::Input(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_runtime_binding_scope_and_preserves_the_invocation_input() {
        let input = boolean();
        let context = ExpressionTypeContext {
            glyph_values: None,
            input: &input,
            immutable_values: &BTreeMap::new(),
            structured_types: &BTreeMap::new(),
            literal_types: &BTreeMap::new(),
            numeric_types: &BTreeSet::new(),
            semantic_kinds: &BTreeMap::new(),
        };
        let source = "(let flag = . let alternate = !flag in alternate || .)";
        let syntax = crate::pure_expression::parse(source, source, 0).unwrap();
        let checked = check_expression(&syntax, &context).unwrap();
        assert_eq!(checked.value_type, input);

        for (source, offending) in [
            ("(let flag = flag in .)", "flag"),
            ("(let flag = later let later = . in flag)", "later"),
            ("(let flag = . let flag = . in flag)", "flag"),
            ("(let flag = . in flag) || flag", "flag"),
            ("(let flag = . in .)", "flag"),
            ("(flag = flag; .)", "flag"),
            ("(flag = later; later = .; flag)", "later"),
            ("(flag = .; flag = .; flag)", "flag"),
            ("(flag = .; flag) || flag", "flag"),
        ] {
            let syntax = crate::pure_expression::parse(source, source, 0).unwrap();
            let error = check_expression(&syntax, &context).unwrap_err();
            assert_eq!(&source[error.span.start..error.span.end], offending);
        }
    }

    #[test]
    fn portable_bindings_round_trip_and_remain_lazy() {
        use crate::{PortableExpressionOperation, PortableExpressionProgram};
        let input = CheckedExpressionType::semantic("value/i32");
        let context = ExpressionTypeContext {
            glyph_values: None,
            input: &input,
            immutable_values: &BTreeMap::new(),
            structured_types: &BTreeMap::new(),
            literal_types: &BTreeMap::new(),
            numeric_types: &BTreeSet::new(),
            semantic_kinds: &BTreeMap::new(),
        };
        let source =
            ". == 0 ? . : (let quotient = . / . let twice = quotient + quotient in twice + .)";
        let syntax = crate::pure_expression::parse(source, source, 0).unwrap();
        let checked = check_expression(&syntax, &context).unwrap();
        let program = PortableExpressionProgram::from_checked(&checked).unwrap();
        let definitions = ". == 0 ? . : (quotient = . / .; twice = quotient + quotient; twice + .)";
        let syntax = crate::pure_expression::parse(definitions, definitions, 0).unwrap();
        let checked_definitions = check_expression(&syntax, &context).unwrap();
        assert_eq!(
            program,
            PortableExpressionProgram::from_checked(&checked_definitions).unwrap()
        );
        let hex = crate::expression_program::checked_canonical_hex(&checked).unwrap();
        assert_eq!(program.canonical_hex().unwrap(), hex);
        let mut decoded = PortableExpressionProgram::from_canonical_hex(&hex).unwrap();
        assert_eq!(decoded, program);
        let mut prepared = crate::PreparedPortableExpressionEvaluator::new(&decoded).unwrap();
        assert_eq!(
            prepared.evaluate(&0_i32.to_le_bytes()).unwrap(),
            0_i32.to_le_bytes()
        );
        assert_eq!(
            prepared.evaluate(&8_i32.to_le_bytes()).unwrap(),
            10_i32.to_le_bytes()
        );
        assert_eq!(
            decoded.evaluate(&0_i32.to_le_bytes()).unwrap(),
            0_i32.to_le_bytes()
        );
        assert_eq!(
            decoded.evaluate(&8_i32.to_le_bytes()).unwrap(),
            10_i32.to_le_bytes()
        );

        decoded.root.operation = PortableExpressionOperation::Local(0);
        let orphan = decoded.canonical_bytes().unwrap();
        assert!(PortableExpressionProgram::from_canonical_bytes(&orphan).is_err());
    }
}
