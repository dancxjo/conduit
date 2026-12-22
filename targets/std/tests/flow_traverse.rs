//! Authoring checks for exact finite traversal and source reductions.
use conduit_core::*;
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ProfileCatalog, StartupCatalog,
};

#[test]
fn one_authored_bridge_expands_against_exact_sizes() {
    const SOURCE: &str = "type Vector = collection I32 = N\nplot elements (\n >> source: Vector <= 1024B\n values: I32...| <= 4B >>\n) {\n source >> flow/traverse() >> values\n}\n";
    for count in [3, 64] {
        let source = SOURCE.replace("= N", &format!("= {count}"));
        let syntax = parse_syntax_document(&source);
        let types = check_syntax_document(
            &parse_syntax_document(source.lines().next().unwrap()),
            &StartupCatalog::new(),
        )
        .unwrap();
        let collection = &types.native_types[0].value_type;
        let element = CheckedValueContract::new(kind_id("value/i32"), 4, vec![]).unwrap();
        let mut startup = StartupCatalog::new();
        let mut profiles = ProfileCatalog::new();
        conduit_semantic_catalog::install_flow_traverse_kind(
            collection,
            1024,
            &element,
            &mut startup,
            &mut profiles,
        )
        .unwrap();
        let checked = check_syntax_document(&syntax, &startup).unwrap();
        let authored =
            expand_canonical_plot_for_authoring(&checked, "elements", &profiles).unwrap();
        let [gear] = authored.expanded.gears.as_slice() else {
            panic!("one traversal");
        };
        let offer = conduit_std_offers::flow_traverse_offer(collection, 1024, &element).unwrap();
        assert!(gear.accepts_realization(&offer));
        assert_eq!(
            gear.outputs[0].temporal,
            PortTemporal::Flow { closes: true }
        );
    }
}

#[test]
fn same_source_reduction_checks_at_three_and_sixty_four_items() {
    const REDUCTION: &str = include_str!("../../../semantics/ai/finite_numeric_reductions.conduit");
    let accumulator_type = StructuredInfoType::leaf(kind_id("value/i64")).unwrap();
    let item_type = StructuredInfoType::leaf(kind_id("value/i32")).unwrap();
    let accumulator = CheckedValueContract::new(kind_id("value/i64"), 8, vec![]).unwrap();
    let item = CheckedValueContract::new(kind_id("value/i32"), 4, vec![]).unwrap();
    for count in [3, 64] {
        let declaration = format!("type IntegerVector<N: U16> = collection I32 = N\ntype Vector = IntegerVector<{count}>\n");
        let types =
            check_syntax_document(&parse_syntax_document(&declaration), &StartupCatalog::new())
                .unwrap();
        let collection = &types
            .native_types
            .iter()
            .find(|entry| entry.name == "Vector")
            .unwrap()
            .value_type;
        let mut startup = StartupCatalog::new();
        let mut profiles = ProfileCatalog::new();
        conduit_semantic_catalog::install_flow_traverse_kind(
            collection,
            1024,
            &item,
            &mut startup,
            &mut profiles,
        )
        .unwrap();
        conduit_semantic_catalog::install_value_pair_kind(
            &accumulator,
            &accumulator_type,
            &item,
            &item_type,
            &mut startup,
            &mut profiles,
        )
        .unwrap();
        let (import, reduction) = REDUCTION.split_once('\n').unwrap();
        let source = format!("{import}\n{declaration}{reduction}\nplot fixture (\n >> vector: Vector <= 1024B\n total: I64 <= 8B >>\n) {{\n reduce: numeric/squared-norm(samples = Vector, capacity = {count})\n vector >> reduce.vector\n reduce.result >> total\n}}\n");
        let checked = check_syntax_document(&parse_syntax_document(&source), &startup).unwrap();
        let expanded = expand_canonical_plot_for_authoring(&checked, "fixture", &profiles)
            .unwrap()
            .expanded;
        expanded.validate_expansion().unwrap();
        assert_eq!(expanded.activations[0].mode.maximum_items(), Some(count));
        assert_eq!(
            expanded.activations[0].initial_accumulator_bytes.as_deref(),
            Some(0_i64.to_le_bytes().as_slice())
        );
    }
}
