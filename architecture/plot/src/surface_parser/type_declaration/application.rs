//! Shared angle-bracket application grammar for Type families and containers.
use super::*;

impl Parser<'_> {
    pub(super) fn parse_container_application(
        &self,
        constructor: &str,
        source: &str,
        span: Span,
        depth: usize,
    ) -> Result<TypeExpressionSyntax, (PlotError, Span)> {
        let (_, arguments) = split_generic_application(source)
            .ok_or_else(|| container_argument_error(constructor, span))?;
        let [element, extent] = arguments.as_slice() else {
            return Err(container_argument_error(constructor, span));
        };
        // Both arguments are slices of this exact Source token range.
        let element_start = element.as_ptr() as usize - source.as_ptr() as usize;
        let element = Box::new(self.parse_type_expression_at_depth(
            element,
            element,
            span.start + element_start,
            depth + 1,
        )?);
        let extent_start = extent.as_ptr() as usize - source.as_ptr() as usize;
        let extent = Box::new(self.parse_integer_extent(
            extent,
            span.start + extent_start,
            constructor == "collection",
        )?);
        Ok(match constructor {
            "collection" => TypeExpressionSyntax::Collection {
                element,
                length: extent,
                span,
            },
            _ => TypeExpressionSyntax::Sequence {
                element,
                minimum_items: Box::new(crate::NativeIntegerExpressionSyntax::Literal {
                    value: 0,
                    span,
                }),
                maximum_items: extent,
                span,
            },
        })
    }
}

fn container_argument_error(constructor: &str, span: Span) -> (PlotError, Span) {
    (
        PlotError::InvalidSyntax(format!(
            "{constructor} expects exactly two arguments in {constructor}<Element, N>"
        )),
        span,
    )
}

pub(super) fn split_generic_application(source: &str) -> Option<(&str, Vec<&str>)> {
    let source = source.trim();
    let Some(open) = source.find('<') else {
        return Some((source, Vec::new()));
    };
    if !source.ends_with('>') || open == 0 {
        return None;
    }
    let name = source[..open].trim();
    let body = &source[open + 1..source.len() - 1];
    let mut arguments = Vec::new();
    let mut depth = 0_u16;
    let mut parentheses = 0_u16;
    let mut brackets = 0_u16;
    let mut start = 0;
    for (index, character) in body.char_indices() {
        match character {
            '<' if body.as_bytes().get(index + 1) != Some(&b'=')
                && body.as_bytes().get(index.wrapping_sub(1)) != Some(&b'.') =>
            {
                depth = depth.checked_add(1)?;
            }
            '>' => depth = depth.checked_sub(1)?,
            '(' => parentheses = parentheses.checked_add(1)?,
            ')' => parentheses = parentheses.checked_sub(1)?,
            '[' => brackets = brackets.checked_add(1)?,
            ']' => brackets = brackets.checked_sub(1)?,
            ',' if depth == 0 && parentheses == 0 && brackets == 0 => {
                let argument = body[start..index].trim();
                if argument.is_empty() {
                    return None;
                }
                if arguments.len() >= 15 {
                    return None;
                }
                arguments.push(argument);
                start = index + 1;
            }
            _ => {}
        }
    }
    if depth != 0 || parentheses != 0 || brackets != 0 {
        return None;
    }
    let argument = body[start..].trim();
    if argument.is_empty() {
        return None;
    }
    arguments.push(argument);
    Some((name, arguments))
}
