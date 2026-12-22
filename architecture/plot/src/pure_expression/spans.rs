//! Map expression offsets to retained source spans.
use super::*;

impl Parser<'_> {
    pub(super) fn join(&self, left: Span, right: Span) -> Span {
        self.from(
            left.start - self.source_start,
            right.end - self.source_start,
        )
    }

    pub(super) fn from(&self, start: usize, end: usize) -> Span {
        let start = self.source_start + start;
        let end = self.source_start + end;
        let (line, column) = location(self.source, start);
        let (end_line, end_column) = location(self.source, end);
        Span {
            start,
            end,
            line,
            column,
            end_line,
            end_column,
        }
    }
}
