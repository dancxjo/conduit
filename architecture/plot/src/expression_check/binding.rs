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
    infer(body, expected, &nested, node_types)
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
        let source = "let flag = . in let alternate = !flag in alternate || .";
        let syntax = crate::pure_expression::parse(source, source, 0).unwrap();
        let checked = check_expression(&syntax, &context).unwrap();
        assert_eq!(checked.value_type, input);

        for (source, offending) in [
            ("let flag = flag in .", "flag"),
            ("let flag = later in let later = . in flag", "later"),
            ("let flag = . in let flag = . in flag", "flag"),
            ("(let flag = . in flag) || flag", "flag"),
        ] {
            let syntax = crate::pure_expression::parse(source, source, 0).unwrap();
            let error = check_expression(&syntax, &context).unwrap_err();
            assert_eq!(&source[error.span.start..error.span.end], offending);
        }
    }
}
