use conduit_plot::{
    check_syntax_document, format_syntax, highlight_syntax, parse_syntax_document,
    CheckedCordStage, StartupCatalog, SyntaxHighlightKind,
};

const PAIR: &str = "plot pair (\n >> left: I64\n >> right: I64\n result: I64 >>\n) {\n}\n";

fn source(glyph: &str) -> String {
    format!(
        "sans glyphs\nwith pair as {glyph}\n{PAIR}plot example (\n >> a: I64\n >> b: I64\n result: I64 >>\n) {{\n a {glyph} b >> result\n}}\n"
    )
}

#[test]
fn mathematical_alias_preserves_checked_operand_roles_and_byte_spans() {
    let catalog = StartupCatalog::new();
    let unicode = source("⋅");
    let ascii = source("&>");
    let checked = check_syntax_document(&parse_syntax_document(&unicode), &catalog).unwrap();
    let equivalent = check_syntax_document(&parse_syntax_document(&ascii), &catalog).unwrap();
    assert_ne!(checked.source_document_id, equivalent.source_document_id);
    assert_eq!(
        checked.plots[0].checked_plot_id,
        equivalent.plots[0].checked_plot_id
    );
    let CheckedCordStage::RelationalGear {
        operands,
        gear,
        input_ports,
        output_port,
    } = &checked.plots[0].cords[0].stages[0]
    else {
        panic!("relational Gear");
    };
    assert_eq!(operands, &["a", "b"]);
    assert_eq!(gear.kind, "pair");
    assert_eq!(input_ports, &["left", "right"]);
    assert_eq!(output_port, "result");

    let expansion = &checked.source_sugar_expansions[0];
    let span = expansion.source_span;
    assert_eq!(&unicode[span.start..span.end], "⋅");
    assert_eq!(span.end - span.start, 3);
    assert_eq!(span.end_column - span.column, 1);
    assert!(highlight_syntax(&unicode).unwrap().iter().any(|highlight| {
        highlight.kind == SyntaxHighlightKind::Operator
            && (highlight.start, highlight.end) == (span.start, span.end)
    }));
    let formatted = format_syntax(&unicode, &catalog).unwrap();
    assert_eq!(format_syntax(&formatted, &catalog).unwrap(), formatted);
    let formatted = check_syntax_document(&parse_syntax_document(&formatted), &catalog).unwrap();
    assert_eq!(
        checked.plots[0].checked_plot_id,
        formatted.plots[0].checked_plot_id
    );
}

#[test]
fn repertoire_refuses_unreviewed_spellings_and_requires_lexical_binding() {
    let catalog = StartupCatalog::new();
    for glyph in [
        "·",
        "∑",
        "⋅⋅",
        "⋅^",
        "⋅\u{fe0f}",
        "⋅\u{200b}",
        "⋅\u{202e}",
        "⋅\u{0007}",
    ] {
        assert!(
            !parse_syntax_document(&source(glyph)).diagnostics.is_empty(),
            "{glyph:?}"
        );
    }
    for glyph in ["⋅", "⊙", "⊗", "×", "⊕", "∧", "∨", "⋈"] {
        let source = source(glyph);
        assert!(check_syntax_document(&parse_syntax_document(&source), &catalog).is_ok());
        let unbound = source.replace(&format!("with pair as {glyph}\n"), "");
        assert!(check_syntax_document(&parse_syntax_document(&unbound), &catalog).is_err());
    }
}

#[test]
fn mathematical_alias_keeps_existing_collision_arity_and_grouping_checks() {
    let catalog = StartupCatalog::new();
    let base = source("⋅");
    let second = PAIR.replacen("plot pair", "plot other", 1);
    let two_targets = base.replace(PAIR, &format!("{PAIR}{second}"));
    let colliding = two_targets.replace("with pair as ⋅\n", "with pair as ⋅\nwith other as ⋅\n");
    let wrong_arity = base.replace("a ⋅ b >>", "a ⋅ b ⋅ a >>");
    let mixed = base.replace("a ⋅ b >>", "a ⋅ b ⊙ a >>");
    for (source, message) in [
        (colliding, "duplicate with alias"),
        (wrong_arity, "supplies 3 operands"),
        (mixed, "mixed adjacent glyphs require explicit grouping"),
    ] {
        let failure = check_syntax_document(&parse_syntax_document(&source), &catalog).unwrap_err();
        assert!(failure.message.contains(message), "{failure:?}");
    }

    let changed = two_targets.replace("with pair as", "with other as");
    let checked = check_syntax_document(&parse_syntax_document(&changed), &catalog).unwrap();
    assert_eq!(checked.source_sugar_expansions[0].ordinary_kind, "other");
}
