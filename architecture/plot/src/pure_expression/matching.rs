//! Parse finite variant arms in a parenthesized expression.
use super::*;
use crate::syntax::ExpressionMatchArm;

impl Parser<'_> {
    pub(super) fn match_group(
        &mut self,
        start: usize,
        scrutinee: ExpressionSyntax,
        depth: usize,
    ) -> Result<ExpressionSyntax, (String, Span)> {
        self.arrow()?;
        self.take('?')?;
        self.take('{')?;
        self.whitespace();
        let mut arms = Vec::new();
        while self.peek() == Some('[') {
            self.bump();
            self.whitespace();
            if self.peek().is_none() {
                return Err(self.error("expected a qualified variant case"));
            }
            let owner = self.name("expected the variant Type")?;
            self.take('.')?;
            if self.peek().is_none() {
                return Err(self.error("expected a qualified variant case"));
            }
            let case = self.name("expected a declared variant case")?;
            self.take(']')?;
            self.arrow()?;
            let body = self.expression(0, depth + 1)?;
            arms.push(ExpressionMatchArm { owner, case, body });
            self.whitespace();
        }
        if arms.is_empty() {
            return Err(self.error("expected at least one qualified variant arm"));
        }
        self.take('}')?;
        self.take(')')?;
        Ok(ExpressionSyntax::Match {
            scrutinee: Box::new(scrutinee),
            arms,
            span: self.from(start, self.offset),
        })
    }

    fn arrow(&mut self) -> Result<(), (String, Span)> {
        self.whitespace();
        if !self.text[self.offset..].starts_with(">>") {
            return Err(self.error("expected '>>' in variant expression"));
        }
        self.offset += 2;
        Ok(())
    }
}
