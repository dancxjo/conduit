//! The editor replaces one checked field using the original invocation's byte spans.
use conduit_plot::{
    check_syntax_document_with_literal_constructors, checked_physical_catalog_for_document,
    expand_canonical_plot_for_authoring, parse_syntax_document,
    parse_syntax_document_with_glyph_notations, BackStatement, ProfileCatalog,
};
use patchbay_graph::{authoring::replace_argument, PatchbayGraph};

fn edit(source: &str, index: usize, key: &str, spelling: &str) -> String {
    let document = parse_syntax_document(source);
    assert!(
        document.diagnostics.is_empty(),
        "{:?}",
        document.diagnostics
    );
    let BackStatement::NamedGear(gear) = &document.plots[0].back[0] else {
        panic!("expected the authored Gear")
    };
    replace_argument(source, &gear.invocation, index, key, spelling).unwrap()
}

fn check(source: &str) -> Result<PatchbayGraph, String> {
    let mut profile = ProfileCatalog::new();
    profile
        .insert_kind(conduit_semantic_catalog::quantity_map_semantic_contract())
        .unwrap();
    let startup = checked_physical_catalog_for_document(
        &parse_syntax_document(""),
        &profile.startup_catalog().unwrap(),
    )
    .unwrap();
    let syntax = parse_syntax_document_with_glyph_notations(source, &startup);
    let checked = check_syntax_document_with_literal_constructors(&syntax, &startup, &profile)
        .map_err(|e| e.message)?;
    let expanded = expand_canonical_plot_for_authoring(&checked, "making", &profile)
        .map_err(|e| e.to_string())?;
    Ok(PatchbayGraph::from_authoring(&expanded).unwrap())
}

fn mapping(bounds: &str) -> String {
    format!("plot making {{\n    map: math/map-quantity(0, 1000000, {bounds}, 1, °C, \"refuse\", \"exact\")\n}}\n")
}

#[test]
fn fixed_quantity_edits_replace_only_the_selected_endpoints() {
    let source = mapping("0, 100");
    let before = check(&source).unwrap();
    let lower = edit(&source, 2, "target-minimum", "20");
    assert_eq!(lower, mapping("20, 100"));
    let fixed = edit(&lower, 3, "target-maximum", "20");
    assert_eq!(fixed, mapping("20, 20"));
    let after = check(&fixed).unwrap();
    assert_ne!(before.checked_plot_id, after.checked_plot_id);
    assert_eq!(edit(&fixed, 3, "target-maximum", "21"), mapping("20, 21"));
    let invalid = edit(&fixed, 5, "unit", "unknown-unit");
    assert!(check(&invalid).is_err());
    assert_eq!(check(&fixed).unwrap(), after);
}

#[test]
fn shorter_target_does_not_replace_a_prefix_of_the_source_bound() {
    let source = mapping("0, 100");
    assert_eq!(edit(&source, 3, "target-maximum", "65"), mapping("0, 65"));
}

#[test]
fn named_values_can_repeat_their_own_key_or_an_earlier_literal() {
    let source = "plot café {\n g: sample( \"α,β\",  \"α,β\",  limit =   limit, unit =  t  )\n}\n";
    assert_eq!(
        edit(source, 1, "label", "\"µ\""),
        "plot café {\n g: sample( \"α,β\",  \"µ\",  limit =   limit, unit =  t  )\n}\n"
    );
    assert_eq!(
        edit(source, 2, "limit", "9"),
        source.replace("=   limit", "=   9")
    );
    assert_eq!(edit(source, 3, "unit", "m"), source.replace("=  t", "=  m"));
}
