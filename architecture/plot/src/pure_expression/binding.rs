//! Parse immutable invocation-local bindings without changing precedence.
use super::*;

impl Parser<'_> {
    pub(super) fn binding(
        &mut self,
        start: usize,
        depth: usize,
    ) -> Result<ExpressionSyntax, (String, Span)> {
        self.offset += "let".len();
        self.whitespace();
        const EXPECTED_NAME: &str = "expected a runtime binding name after 'let'";
        if self.peek().is_none() {
            return Err(self.error(EXPECTED_NAME));
        }
        let name = self.name(EXPECTED_NAME)?;
        self.take('=')?;
        let initializer = self.expression(0, depth + 1)?;
        if !self.keyword("in") {
            return Err(self.error("expected 'in' after runtime binding initializer"));
        }
        self.offset += "in".len();
        let body = self.expression(0, depth + 1)?;
        Ok(ExpressionSyntax::Binding {
            name,
            initializer: Box::new(initializer),
            span: self.from(start, body.span().end - self.source_start),
            body: Box::new(body),
        })
    }

    pub(super) fn keyword(&self, word: &str) -> bool {
        self.text[self.offset..]
            .strip_prefix(word)
            .and_then(|tail| tail.chars().next())
            .is_some_and(char::is_whitespace)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_incomplete_bindings_with_source_spans() {
        for source in ["let ", "let value =", "let value = .", "let value = . in "] {
            let (_, span) = parse(source, source, 0).unwrap_err();
            assert!(span.start <= span.end && span.end <= source.len());
        }
    }
}
