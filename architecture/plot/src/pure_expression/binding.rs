//! Parse immutable invocation-local bindings without changing precedence.
use super::*;

impl Parser<'_> {
    pub(super) fn binding_group(
        &mut self,
        start: usize,
        depth: usize,
    ) -> Result<ExpressionSyntax, (String, Span)> {
        let mut clauses = Vec::new();
        while self.keyword("let") {
            self.enter(depth + clauses.len() + 1)?;
            let clause_start = self.offset;
            self.offset += "let".len();
            self.whitespace();
            const EXPECTED_NAME: &str = "expected a runtime binding name after 'let'";
            if self.peek().is_none() {
                return Err(self.error(EXPECTED_NAME));
            }
            let name = self.name(EXPECTED_NAME)?;
            self.take('=')?;
            let initializer = self.expression(0, depth + clauses.len() + 1)?;
            clauses.push((clause_start, name, initializer));
        }
        if !self.keyword("in") {
            return Err(self.error("expected 'in' after runtime binding clauses"));
        }
        self.offset += "in".len();
        self.finish_bindings(start, depth, clauses)
    }

    pub(super) fn starts_definition(&self) -> bool {
        let text = &self.text[self.offset..];
        let name_end = text
            .find(|character: char| !character.is_alphanumeric() && !matches!(character, '_' | '-'))
            .unwrap_or(text.len());
        is_name(&text[..name_end])
            && text[name_end..]
                .trim_start()
                .strip_prefix('=')
                .is_some_and(|tail| !tail.starts_with('='))
    }

    pub(super) fn definition_group(
        &mut self,
        start: usize,
        depth: usize,
    ) -> Result<ExpressionSyntax, (String, Span)> {
        let mut clauses = Vec::new();
        while self.starts_definition() {
            self.enter(depth + clauses.len() + 1)?;
            let clause_start = self.offset;
            let name = self.name("expected an invocation-local binding name")?;
            self.take('=')?;
            let initializer = self.expression(0, depth + clauses.len() + 1)?;
            self.take(';')?;
            clauses.push((clause_start, name, initializer));
            self.whitespace();
        }
        self.finish_bindings(start, depth, clauses)
    }

    fn finish_bindings(
        &mut self,
        start: usize,
        depth: usize,
        mut clauses: Vec<(usize, SpannedText, ExpressionSyntax)>,
    ) -> Result<ExpressionSyntax, (String, Span)> {
        let mut body = self.expression(0, depth + clauses.len())?;
        self.take(')')?;
        let end = self.offset;
        while let Some((clause_start, name, initializer)) = clauses.pop() {
            let begin = if clauses.is_empty() {
                start
            } else {
                clause_start
            };
            body = ExpressionSyntax::Binding {
                name,
                initializer: Box::new(initializer),
                body: Box::new(body),
                span: self.from(begin, end),
            };
        }
        Ok(body)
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
        for source in [
            "(let ",
            "(let value =",
            "(let value = .",
            "(let value = . in ",
        ] {
            let (_, span) = parse(source, source, 0).unwrap_err();
            assert!(span.start <= span.end && span.end <= source.len());
        }
    }
}
