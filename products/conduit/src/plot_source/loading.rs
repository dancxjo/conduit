//! Select immutable installed catalogues from the captured Source.
#[cfg(target_os = "linux")]
use super::catalogs;
#[cfg(all(test, target_os = "linux"))]
use super::measurement;
use super::{catalogs::shared_standard_catalogs, shared_dsp_catalogs, CanonicalSource};

/// Take immutable capture ownership; callers separately fund checking and retention.
/// The bytes and descriptive identity never grant adoption or execution authority.
pub(crate) fn parse_owned(source: String) -> Result<CanonicalSource, String> {
    #[cfg(all(test, target_os = "linux"))]
    measurement::mark("load");
    let standard = shared_standard_catalogs()?;
    #[cfg(all(test, target_os = "linux"))]
    measurement::mark("standard");
    let (mut startup, mut profiles) = (&standard.0, &standard.1);
    let mut syntax = conduit_plot::parse_syntax_document_with_glyph_notations(&source, startup);
    #[cfg(all(test, target_os = "linux"))]
    measurement::mark("parse");
    // Canonical paths remain present in direct invocations, Type references or
    // explicit `with` declarations. Kind aliases resolve only to exact installed
    // paths, so their declarations retain the dependency. Quoted text and
    // comments must not turn an unrelated Body into DSP preparation.
    let needs_dsp = syntax.tokens.iter().any(|token| {
        token.kind == conduit_plot::CstTokenKind::Lexeme
            && (token.text == "audio/dsp" || token.text.starts_with("audio/dsp/"))
    });
    if needs_dsp {
        let dsp = shared_dsp_catalogs()?;
        #[cfg(all(test, target_os = "linux"))]
        measurement::mark("dsp");
        (startup, profiles) = (&dsp.0, &dsp.1);
        syntax = conduit_plot::parse_syntax_document_with_glyph_notations(&source, startup);
    }
    #[cfg(target_os = "linux")]
    if syntax
        .tokens
        .iter()
        .any(|t| t.kind == conduit_plot::CstTokenKind::Lexeme && t.text == "structured-info/result")
    {
        let numeric = catalogs::shared_numeric_values(needs_dsp)?;
        #[cfg(all(test, target_os = "linux"))]
        measurement::mark("numeric_ready");
        (startup, profiles) = (&numeric.0, &numeric.1);
        syntax = conduit_plot::parse_syntax_document_with_glyph_notations(&source, startup);
        #[cfg(all(test, target_os = "linux"))]
        measurement::mark("second_parse");
    }
    Ok(CanonicalSource {
        source,
        syntax,
        startup,
        profiles,
    })
}
