//! Finite lossless lexical highlighting for canonical Conduit source.

use crate::{tokenize_losslessly, MAXIMUM_PLOT_SOURCE_BYTES};
use alloc::vec::Vec;

/// Every highlight span covers at least one source byte, so the source bound is
/// also a strict upper bound on the number of spans.
pub const MAXIMUM_SYNTAX_HIGHLIGHT_SPANS: usize = MAXIMUM_PLOT_SOURCE_BYTES;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SyntaxHighlightKind {
    Whitespace,
    Comment,
    Keyword,
    Name,
    Identity,
    String,
    Number,
    Literal,
    Operator,
    Delimiter,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SyntaxHighlightSpan {
    pub start: usize,
    pub end: usize,
    pub kind: SyntaxHighlightKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SyntaxHighlightRefusal {
    SourceTooLarge,
    TooManyTokens,
    TooManySpans,
}

/// Classifies exact UTF-8 byte spans without requiring the source to parse.
///
/// This deliberately starts from the plot surface's lossless tokenizer. An
/// incomplete quote, missing delimiter, or otherwise temporarily invalid edit
/// can therefore still be highlighted while syntax diagnostics remain a
/// separate concern.
pub fn highlight_syntax(source: &str) -> Result<Vec<SyntaxHighlightSpan>, SyntaxHighlightRefusal> {
    if source.len() > MAXIMUM_PLOT_SOURCE_BYTES {
        return Err(SyntaxHighlightRefusal::SourceTooLarge);
    }
    // Preserve the parser's exact token-admission bound without changing CST
    // identity. Highlight segmentation is separately quote-aware because an
    // incomplete embedded string may legally contain whitespace while edited.
    tokenize_losslessly(source).map_err(|_| SyntaxHighlightRefusal::TooManyTokens)?;
    let mut spans = Vec::new();
    scan_source(source, &mut spans, None)?;
    Ok(spans)
}

/// Highlight declared glyph payloads as opaque literal bytes. The scope must
/// come from normal checked import resolution; highlighting admits no values.
pub fn highlight_syntax_in_scope(
    source: &str,
    scope: &crate::GlyphNotationScope,
) -> Result<Vec<SyntaxHighlightSpan>, SyntaxHighlightRefusal> {
    if source.len() > MAXIMUM_PLOT_SOURCE_BYTES {
        return Err(SyntaxHighlightRefusal::SourceTooLarge);
    }
    tokenize_losslessly(source).map_err(|_| SyntaxHighlightRefusal::TooManyTokens)?;
    let mut spans = Vec::new();
    scan_source(source, &mut spans, Some(scope))?;
    Ok(spans)
}

fn scan_source(
    source: &str,
    spans: &mut Vec<SyntaxHighlightSpan>,
    scope: Option<&crate::GlyphNotationScope>,
) -> Result<(), SyntaxHighlightRefusal> {
    let bytes = source.as_bytes();
    let mut offset = 0;
    while offset < bytes.len() {
        if let Some(literal) = scope.and_then(|scope| scope.scan_at(source, offset)) {
            let opener_bytes = literal.branch.delimiter.pair().0.len_utf8();
            let closer_bytes = literal.branch.delimiter.pair().1.len_utf8();
            let payload_start = offset + literal.payload_bytes.start;
            let payload_end = offset + literal.payload_bytes.end;
            push(
                spans,
                offset,
                payload_start - opener_bytes,
                SyntaxHighlightKind::Name,
            )?;
            push(
                spans,
                payload_start - opener_bytes,
                payload_start,
                SyntaxHighlightKind::Delimiter,
            )?;
            push(
                spans,
                payload_start,
                payload_end,
                SyntaxHighlightKind::Literal,
            )?;
            push(
                spans,
                payload_end,
                payload_end + closer_bytes,
                SyntaxHighlightKind::Delimiter,
            )?;
            let end = offset + literal.consumed_bytes;
            push(
                spans,
                payload_end + closer_bytes,
                end,
                SyntaxHighlightKind::Name,
            )?;
            offset = end;
            continue;
        }
        let start = offset;
        let character = source[offset..]
            .chars()
            .next()
            .expect("offset remains on a character boundary");
        let kind = if character.is_whitespace() {
            offset += character.len_utf8();
            while offset < bytes.len() {
                let next = source[offset..]
                    .chars()
                    .next()
                    .expect("offset remains on a character boundary");
                if !next.is_whitespace() {
                    break;
                }
                offset += next.len_utf8();
            }
            SyntaxHighlightKind::Whitespace
        } else if character == '#' {
            offset += character.len_utf8();
            while offset < bytes.len() {
                let next = source[offset..]
                    .chars()
                    .next()
                    .expect("offset remains on a character boundary");
                if next == '\n' {
                    break;
                }
                offset += next.len_utf8();
            }
            SyntaxHighlightKind::Comment
        } else if source[offset..].starts_with("r\"") {
            offset = raw_quoted_end(source, offset);
            SyntaxHighlightKind::String
        } else if matches!(character, '\'' | '"') {
            offset = quoted_end(source, offset, character);
            SyntaxHighlightKind::String
        } else if let Some((length, kind)) = punctuation(&source[offset..]) {
            offset += length;
            kind
        } else {
            offset += character.len_utf8();
            while offset < bytes.len() {
                let next = source[offset..]
                    .chars()
                    .next()
                    .expect("offset remains on a character boundary");
                if next.is_whitespace()
                    || next == '#'
                    || matches!(next, '\'' | '"')
                    || punctuation(&source[offset..]).is_some()
                {
                    break;
                }
                offset += next.len_utf8();
            }
            classify_word(&source[start..offset])
        };
        push(spans, start, offset, kind)?;
    }
    Ok(())
}

fn raw_quoted_end(text: &str, start: usize) -> usize {
    let content = start + 2;
    text[content..]
        .find('"')
        .map_or(text.len(), |end| content + end + 1)
}

fn quoted_end(text: &str, start: usize, quote: char) -> usize {
    let mut offset = start + quote.len_utf8();
    let mut escaped = false;
    while offset < text.len() {
        let character = text[offset..]
            .chars()
            .next()
            .expect("offset remains on a character boundary");
        offset += character.len_utf8();
        if character == quote && !escaped {
            break;
        }
        escaped = character == '\\' && !escaped;
        if character != '\\' {
            escaped = false;
        }
    }
    offset
}

fn punctuation(text: &str) -> Option<(usize, SyntaxHighlightKind)> {
    if text.starts_with("...|") {
        return Some((4, SyntaxHighlightKind::Operator));
    }
    if text.starts_with("...") {
        return Some((3, SyntaxHighlightKind::Operator));
    }
    let glyph_length = text
        .char_indices()
        .take_while(|(_, character)| matches!(character, '<' | '>' | '&' | '?' | '@' | '^'))
        .take(8)
        .map(|(offset, character)| offset + character.len_utf8())
        .last()
        .unwrap_or(0);
    if glyph_length > 0 && crate::surface_lex::is_glyph(&text[..glyph_length]) {
        return Some((glyph_length, SyntaxHighlightKind::Operator));
    }
    let character = text.chars().next()?;
    let following = &text[character.len_utf8()..];
    if crate::surface_lex::mathematical_gear_glyph_v1(character) {
        return Some((character.len_utf8(), SyntaxHighlightKind::Operator));
    }
    match character {
        '(' | ')' | '{' | '}' | '[' | ']' | ',' => {
            Some((character.len_utf8(), SyntaxHighlightKind::Delimiter))
        }
        ':' | '=' | '>' | '|' | '!' | '~' | '$' | '?' => {
            Some((character.len_utf8(), SyntaxHighlightKind::Operator))
        }
        '.' if following
            .chars()
            .next()
            .is_none_or(|next| next.is_whitespace() || next == '}') =>
        {
            Some((character.len_utf8(), SyntaxHighlightKind::Literal))
        }
        '_' if following
            .chars()
            .next()
            .is_none_or(|next| next.is_whitespace() || matches!(next, '>' | '}')) =>
        {
            Some((character.len_utf8(), SyntaxHighlightKind::Literal))
        }
        _ => None,
    }
}

fn classify_word(word: &str) -> SyntaxHighlightKind {
    match word {
        "plot" | "host" | "body" | "pack" | "ship" | "need" | "version" | "pool" | "with"
        | "as" | "from" | "sans" | "glyphs" | "in" | "is" | "not" | "type" | "form" | "kind" => {
            SyntaxHighlightKind::Keyword
        }
        "true" | "false" => SyntaxHighlightKind::Literal,
        _ if word.parse::<i128>().is_ok() || word.parse::<u128>().is_ok() => {
            SyntaxHighlightKind::Number
        }
        _ if conduit_core::Quantity::parse_plot_literal(word).is_ok()
            || conduit_core::Quantity::parse_plot_literal(word).is_ok() =>
        {
            SyntaxHighlightKind::Number
        }
        _ if word.contains('/') || word.contains('.') || word.contains('@') => {
            SyntaxHighlightKind::Identity
        }
        _ => SyntaxHighlightKind::Name,
    }
}

fn push(
    spans: &mut Vec<SyntaxHighlightSpan>,
    start: usize,
    end: usize,
    kind: SyntaxHighlightKind,
) -> Result<(), SyntaxHighlightRefusal> {
    if start == end {
        return Ok(());
    }
    if spans.len() == MAXIMUM_SYNTAX_HIGHLIGHT_SPANS {
        return Err(SyntaxHighlightRefusal::TooManySpans);
    }
    spans.push(SyntaxHighlightSpan { start, end, kind });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parse_syntax_document, MAXIMUM_PLOT_TOKENS};
    use alloc::{string::String, vec};

    #[test]
    fn with_and_glyph_header_words_are_language_keywords() {
        let source = "sans glyphs\nwith text/upper as ^^\nplot example {\n}\n";
        let spans = highlight_syntax(source).unwrap();
        let pieces = spans
            .iter()
            .map(|span| (span.kind, &source[span.start..span.end]))
            .collect::<Vec<_>>();
        for keyword in ["sans", "glyphs", "with", "as", "plot"] {
            assert!(pieces.contains(&(SyntaxHighlightKind::Keyword, keyword)));
        }
        assert!(pieces.contains(&(SyntaxHighlightKind::Identity, "text/upper")));
        assert!(pieces.contains(&(SyntaxHighlightKind::Operator, "^^")));
    }

    #[test]
    fn kind_parameter_uses_the_compile_time_keyword() {
        let source =
            "plot apply (\n transform: kind (\n  value: Text >> mapped: Text\n )\n) {\n}\n";
        let spans = highlight_syntax(source).unwrap();
        assert!(pieces(source, &spans).contains(&(SyntaxHighlightKind::Keyword, "kind")));
    }

    #[test]
    fn pack_source_uses_the_shared_lossless_highlighter() {
        let source = "pack house/sensors (\n version = 1.4.0\n) {\n ship temperature\n need math/geometry = ^2.1\n}\n";
        let spans = highlight_syntax(source).unwrap();
        let pieces = pieces(source, &spans);
        for keyword in ["pack", "version", "ship", "need"] {
            assert!(pieces.contains(&(SyntaxHighlightKind::Keyword, keyword)));
        }
        assert!(pieces.contains(&(SyntaxHighlightKind::Identity, "house/sensors")));
        assert!(pieces.contains(&(SyntaxHighlightKind::Identity, "math/geometry")));
        assert_eq!(
            spans
                .iter()
                .map(|span| &source[span.start..span.end])
                .collect::<String>(),
            source
        );
    }

    #[test]
    fn checked_pattern_spelling_is_one_lossless_language_construct() {
        let source = "plot code (\n value: Text <= 16B ~ /[A-Z]{2}[0-9]{4}/\n) {\n}\n";
        let spans = highlight_syntax(source).unwrap();
        let pieces = pieces(source, &spans);
        assert!(pieces.contains(&(SyntaxHighlightKind::Operator, "~")));
        assert_eq!(
            spans
                .iter()
                .map(|span| &source[span.start..span.end])
                .collect::<String>(),
            source
        );
    }

    #[test]
    fn named_type_parameter_uses_the_compile_time_keyword() {
        let source = "plot identity (\n item: type\n >> value: item\n result: item >>\n) {\n}\n";
        let spans = highlight_syntax(source).unwrap();
        let pieces = pieces(source, &spans);
        assert!(pieces.contains(&(SyntaxHighlightKind::Keyword, "type")));
        assert!(pieces.contains(&(SyntaxHighlightKind::Name, "item")));
    }

    #[test]
    fn composed_refinement_words_are_language_keywords() {
        let source = "plot value (\n count: Count in 1..=4 in [2, 3, 4]\n) {\n}\n";
        let spans = highlight_syntax(source).unwrap();
        let pieces = pieces(source, &spans);
        assert!(pieces.contains(&(SyntaxHighlightKind::Keyword, "in")));
    }
    fn pieces<'a>(
        source: &'a str,
        spans: &'a [SyntaxHighlightSpan],
    ) -> Vec<(SyntaxHighlightKind, &'a str)> {
        spans
            .iter()
            .map(|span| (span.kind, &source[span.start..span.end]))
            .collect()
    }

    #[test]
    fn canonical_source_is_lossless_and_grammar_aware() {
        let source = "plot hello (\n  name: value/text = \"reader\"\n  tick: value/u64@1... >>\n) {\n  count = 42\n  source: text/constant(value=\"hi\")\n  source.output >> sink.input\n}.\n";
        assert!(parse_syntax_document(source).diagnostics.is_empty());
        let spans = highlight_syntax(source).unwrap();
        let reconstructed: String = spans
            .iter()
            .map(|span| &source[span.start..span.end])
            .collect();
        assert_eq!(reconstructed, source);
        let pieces = pieces(source, &spans);
        for expected in [
            (SyntaxHighlightKind::Keyword, "plot"),
            (SyntaxHighlightKind::Literal, "."),
            (SyntaxHighlightKind::Identity, "value/text"),
            (SyntaxHighlightKind::String, "\"reader\""),
            (SyntaxHighlightKind::Operator, "..."),
            (SyntaxHighlightKind::Number, "42"),
            (SyntaxHighlightKind::Identity, "text/constant"),
            (SyntaxHighlightKind::Identity, "source.output"),
        ] {
            assert!(
                pieces.contains(&expected),
                "missing {expected:?} in {pieces:?}"
            );
        }
    }

    #[test]
    fn incomplete_invalid_edit_still_highlights_exact_source() {
        let source = "plot unfinished {\n  message: text/constant(value=\"still typing\n";
        assert!(!parse_syntax_document(source).diagnostics.is_empty());
        let spans = highlight_syntax(source).unwrap();
        assert_eq!(spans.first().unwrap().kind, SyntaxHighlightKind::Keyword);
        assert_eq!(spans.last().unwrap().kind, SyntaxHighlightKind::String);
        assert_eq!(&source[spans.last().unwrap().start..], "\"still typing\n");
    }

    #[test]
    fn unicode_comments_and_names_keep_utf8_byte_boundaries() {
        let source = "# café\nplot élève {\n}\n";
        let spans = highlight_syntax(source).unwrap();
        for span in &spans {
            assert!(source.is_char_boundary(span.start));
            assert!(source.is_char_boundary(span.end));
        }
        assert!(pieces(source, &spans).contains(&(SyntaxHighlightKind::Comment, "# café")));
    }

    #[test]
    fn inline_comments_are_distinct_from_hashes_inside_strings() {
        let source = "plot note { value = \"channel #7\" # visible note\n}\n";
        let spans = highlight_syntax(source).unwrap();
        let pieces = pieces(source, &spans);
        assert!(pieces.contains(&(SyntaxHighlightKind::String, "\"channel #7\"")));
        assert!(pieces.contains(&(SyntaxHighlightKind::Comment, "# visible note")));
    }

    #[test]
    fn source_and_token_pressure_refuse_distinctly() {
        let oversized = "x".repeat(MAXIMUM_PLOT_SOURCE_BYTES + 1);
        assert_eq!(
            highlight_syntax(&oversized),
            Err(SyntaxHighlightRefusal::SourceTooLarge)
        );
        let token_pressure = "x ".repeat(MAXIMUM_PLOT_TOKENS / 2 + 1);
        assert_eq!(
            highlight_syntax(&token_pressure),
            Err(SyntaxHighlightRefusal::TooManyTokens)
        );
    }

    #[test]
    fn punctuation_and_literals_remain_finite_without_regex_rewriting() {
        let source = "body demo { enabled=true list=[1,2] current=$value stream=value/text...| abnormal=work! cancellation=work~ }";
        let spans = highlight_syntax(source).unwrap();
        let pieces = pieces(source, &spans);
        assert!(pieces.contains(&(SyntaxHighlightKind::Keyword, "body")));
        assert!(pieces.contains(&(SyntaxHighlightKind::Literal, "true")));
        assert!(pieces.contains(&(SyntaxHighlightKind::Operator, "$")));
        assert!(pieces.contains(&(SyntaxHighlightKind::Operator, "...|")));
        assert!(pieces.contains(&(SyntaxHighlightKind::Operator, "!")));
        assert!(pieces.contains(&(SyntaxHighlightKind::Operator, "~")));
        assert!(pieces.contains(&(SyntaxHighlightKind::Delimiter, "[")));
        assert_eq!(
            spans.len(),
            pieces.len(),
            "one bounded span describes each exact piece"
        );
        assert_ne!(spans, vec![]);
    }

    #[test]
    fn scientific_quantity_typography_is_one_preserved_numeric_span() {
        let source = "target = 21°C\ndistance = 3.2m\nangle = 90°\nwidth = 640px\n";
        let spans = highlight_syntax(source).unwrap();
        let pieces = pieces(source, &spans);
        for literal in ["21°C", "3.2m", "90°", "640px"] {
            assert!(pieces.contains(&(SyntaxHighlightKind::Number, literal)));
        }
        assert_eq!(
            spans
                .iter()
                .map(|span| &source[span.start..span.end])
                .collect::<String>(),
            source
        );
    }
}
