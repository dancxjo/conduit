//! Expression bodies bind their one declared runtime input without changing source evidence.
use super::*;
use crate::ExpressionSyntax as E;

pub(super) fn expression_body_cord(
    front: &PlotFront,
    mut expression: Expression,
    span: Span,
) -> Result<BackStatement, (PlotError, Span)> {
    let inputs = front
        .runtime_ports
        .iter()
        .filter(|port| port.direction == RuntimePortDirection::Input)
        .collect::<Vec<_>>();
    let outputs = front
        .runtime_ports
        .iter()
        .filter(|port| port.direction == RuntimePortDirection::Output)
        .collect::<Vec<_>>();
    if inputs.len() != 1 || outputs.len() != 1 || inputs[0].temporal != outputs[0].temporal {
        return Err((
            PlotError::InvalidSyntax(
                "expression-bodied plot requires exactly one runtime input and one runtime output with the same temporal contract; write an ordinary explicit Plot back"
                    .into(),
            ),
            span,
        ));
    }
    bind_input(&mut expression.syntax, &inputs[0].name.text)?;
    Ok(BackStatement::Cord(Cord {
        stages: vec![
            CordStage::Reference(inputs[0].name.clone()),
            CordStage::PureExpression(expression),
            CordStage::Reference(outputs[0].name.clone()),
        ],
        span,
    }))
}

pub(crate) fn bind_input(expression: &mut E, name: &str) -> Result<(), (PlotError, Span)> {
    match expression {
        E::Atomic(value) if value.text == name => *expression = E::Input(value.span),
        E::Projection { value, .. }
        | E::Unary { operand: value, .. }
        | E::Variant { payload: value, .. } => bind_input(value, name)?,
        E::Binary { left, right, .. } => {
            bind_input(left, name)?;
            bind_input(right, name)?;
        }
        E::Match { scrutinee, .. } => bind_input(scrutinee, name)?,
        E::Binding {
            name: binding,
            initializer,
            body,
            ..
        } => {
            if binding.text == name {
                return Err((
                    PlotError::InvalidSyntax("runtime binding shadows the input port".into()),
                    binding.span,
                ));
            }
            bind_input(initializer, name)?;
            bind_input(body, name)?;
        }
        E::Conditional {
            condition,
            when_true,
            when_false,
            ..
        } => {
            bind_input(condition, name)?;
            bind_input(when_true, name)?;
            bind_input(when_false, name)?;
        }
        E::Tuple { values, .. }
        | E::Collection { values, .. }
        | E::SemanticCall {
            arguments: values, ..
        } => {
            for value in values {
                bind_input(value, name)?;
            }
        }
        E::Record { fields, .. } => {
            for field in fields {
                bind_input(&mut field.value, name)?;
            }
        }
        _ => {}
    }
    Ok(())
}

impl<'a> Parser<'a> {
    /// Borrow one contiguous source slice so inner expression spans still index
    /// the original document. Scoped glyphs already own their logical lines.
    pub(super) fn expression_lines(
        &mut self,
        first: SourceLine<'a>,
        body: &str,
    ) -> Result<SourceLine<'a>, (PlotError, Span)> {
        if !body.starts_with('(') {
            return Ok(first);
        }
        let mut stack = Vec::new();
        let mut part = body;
        let mut last = first;
        loop {
            if !crate::surface_lex::scan_delimiters(
                part,
                &mut stack,
                self.glyph_scope.as_ref(),
                |_| {},
            ) {
                return Err((
                    PlotError::InvalidSyntax(
                        "mismatched delimiter or unterminated quote in expression body".into(),
                    ),
                    self.line_span(last),
                ));
            }
            if stack.is_empty() {
                return Ok(SourceLine {
                    text: &self.source[first.start..last.start + last.text.len()],
                    start: first.start,
                    statement_end: last.start - first.start + last.statement_end,
                });
            }
            if last.statement_end != last.text.len() || self.index + 1 == self.lines.len() {
                return Err((
                    PlotError::InvalidSyntax(
                        "expected a closing delimiter before comment or end of expression body"
                            .into(),
                    ),
                    self.line_span(last),
                ));
            }
            self.index += 1;
            last = self.lines[self.index];
            part = last.statement().0;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{check_syntax_document, parse_syntax_document, StartupCatalog};

    #[test]
    fn expression_body_line_breaks_retain_spans_and_checked_identity() {
        let header = "plot scale (\n    >> value: U8\n    result: U8 >>\n) ";
        let flat = "= (value * (2 + 1))";
        let wrapped = "= (\n    value * (2 +\n        1)\n)";
        let source = alloc::format!("{header}{wrapped} # end\n");
        let check = |text: &str| {
            let parsed = parse_syntax_document(text);
            assert!(
                parsed.diagnostics.is_empty(),
                "{text} {:?}",
                parsed.diagnostics
            );
            check_syntax_document(&parsed, &StartupCatalog::new())
                .unwrap_or_else(|e| panic!("{text} {e:?}"))
        };
        let checked = check(&source);
        let formatted = crate::format_syntax(&source, &StartupCatalog::new()).unwrap();
        assert_eq!(
            crate::format_syntax(&formatted, &StartupCatalog::new()).unwrap(),
            formatted
        );
        assert!(formatted.ends_with(") # end\n"));
        let expected = check(&alloc::format!("{header}{flat}\n"));
        let sugar = &checked.source_sugar_expansions[0];
        assert_eq!(
            &source[sugar.source_span.start..sugar.source_span.end],
            wrapped
        );
        assert_eq!(sugar.authored, wrapped);
        assert_ne!(checked.source_document_id, expected.source_document_id);
        assert_eq!(
            checked.plots[0].checked_plot_id,
            expected.plots[0].checked_plot_id
        );
        let expanded = |document: &crate::CheckedSyntaxDocument| {
            crate::expand_canonical_plot_for_authoring(
                document,
                "scale",
                &crate::ProfileCatalog::new(),
            )
            .unwrap()
            .expanded
            .expanded_plot_id
        };
        assert_eq!(expanded(&checked), expanded(&expected));
        assert_eq!(expanded(&checked), expanded(&check(&formatted)));
        let explicit = check(&alloc::format!(
            "{header}{}\n",
            sugar.canonical_replacement.as_ref().unwrap()
        ));
        assert_eq!(
            checked.plots[0].checked_plot_id,
            explicit.plots[0].checked_plot_id
        );
    }

    #[test]
    fn expression_body_requires_closed_delimiters_and_one_expression() {
        for body in [
            "(\n. + 1",
            "(\n. + 1]",
            "(\n. + 1) extra",
            "( # comment\n.)",
        ] {
            let text =
                alloc::format!("plot increment (\n >> value: U8\n result: U8 >>\n) = {body}\n");
            assert!(
                !parse_syntax_document(&text).diagnostics.is_empty(),
                "{body}"
            );
        }
    }
}
