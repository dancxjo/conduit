use crate::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ProfileCatalog, StartupCatalog,
};

const SOURCE: &str = "
plot text/normalize (
 >> value: Text
 mapped: Text >>
) {
 value >> mapped
}

plot flow/each (
 item: type
 result: type
 transform: kind (
  >> value: item
  mapped: result >>
 )
 >> values: item...|
 mapped: result...| >>
) {
 each: activate(maximum-items = 4) transform()
 values >> each.value
 each.mapped >> mapped
}

plot main {
 mapped: flow/each(item = Text, result = Text, transform = text/normalize)
}
";

const SELECT_SOURCE: &str = "
plot text/is-useful (
 >> value: Text
 accepted: Boolean <= 21B >>
) {
}

plot flow/select (
 item: type
 predicate: kind (
  >> value: item
  accepted: Boolean <= 21B >>
 )
 >> values: item...|
 selected: item...| >>
) {
 selection: select(maximum-items = 4) predicate()
 values >> selection.value
 selection.selected >> selected
}

plot main {
 selected: flow/select(item = Text, predicate = text/is-useful)
}
";

const FOLD_SOURCE: &str = "
plot integer/add (
 >> accumulator: U64 <= 28B
 >> item: U64 <= 28B
 combined: U64 <= 28B >>
) {
}

plot flow/fold-integers (
 initial: U64
 >> items: U64...| <= 28B
 result: U64 <= 28B >>
) {
 folder: fold(initial, maximum-items = 4) integer/add()
 items >> folder.item
 folder.combined >> result
}

plot main {
 folded: flow/fold-integers(initial = 7)
}
";

const SCAN_SOURCE: &str = "
plot integer/add (
 >> accumulator: U64 <= 28B
 >> item: U64 <= 28B
 combined: U64 <= 28B >>
) {
}

plot flow/scan-integers (
 initial: U64
 >> items: U64...| <= 28B
 accumulators: U64...| <= 28B >>
) {
 scanner: scan(initial, maximum-items = 4) integer/add()
 items >> scanner.item
 scanner.combined >> accumulators
}

plot main {
 scanned: flow/scan-integers(initial = 7)
}
";

fn checked() -> crate::CheckedSyntaxDocument {
    check_syntax_document(&parse_syntax_document(SOURCE), &StartupCatalog::new()).unwrap()
}

#[test]
fn specialization_retains_one_exact_checked_activation() {
    let checked = checked();
    let each = checked
        .plots
        .iter()
        .find(|plot| plot.name.starts_with("flow/each["))
        .unwrap();
    let activation = each.gears[0].activation.as_ref().unwrap();
    assert_eq!(activation.selected_plot, "text/normalize");
    assert_eq!(activation.input.temporal, conduit_core::PortTemporal::Value);
    assert_eq!(
        activation.output.temporal,
        conduit_core::PortTemporal::Value
    );
}

#[test]
fn activation_law_participates_in_checked_identity() {
    let activated = checked();
    let ordinary_source = SOURCE.replace("activate(maximum-items = 4) transform()", "transform()");
    let ordinary = check_syntax_document(
        &parse_syntax_document(&ordinary_source),
        &StartupCatalog::new(),
    )
    .unwrap();
    let identity = |document: &crate::CheckedSyntaxDocument| {
        document
            .plots
            .iter()
            .find(|plot| plot.name.starts_with("flow/each["))
            .unwrap()
            .checked_plot_id
            .clone()
    };
    assert_ne!(identity(&activated), identity(&ordinary));
}

#[test]
fn expansion_keeps_selected_plot_opaque_and_emits_flow_coordinator() {
    let checked = checked();
    let name = checked
        .plots
        .iter()
        .find(|plot| plot.name.starts_with("flow/each["))
        .unwrap()
        .name
        .clone();
    let expanded = expand_canonical_plot_for_authoring(&checked, &name, &ProfileCatalog::new())
        .unwrap()
        .expanded;
    assert_eq!(expanded.gears.len(), 1);
    assert_eq!(expanded.gears[0].kind_id.as_str(), "flow/each");
    assert_eq!(expanded.activations.len(), 1);
    assert_eq!(expanded.activations[0].selected_plot, "text/normalize");
    assert_eq!(
        expanded.gears[0].inputs[0].temporal,
        conduit_core::PortTemporal::Flow { closes: true }
    );
    assert_eq!(
        expanded.gears[0].outputs[0].temporal,
        conduit_core::PortTemporal::Flow { closes: true }
    );
    assert!(expanded.validate_expansion().is_ok());

    let mut stale = expanded.clone();
    stale.activations[0].selected_checked_plot_id = "other-checked-plot".into();
    assert!(stale.validate_expansion().is_err());
}

#[test]
fn activation_refuses_a_flow_behavior() {
    let source = SOURCE.replace(
        ">> value: Text\n mapped: Text >>",
        ">> value: Text...|\n mapped: Text...| >>",
    );
    let error =
        check_syntax_document(&parse_syntax_document(&source), &StartupCatalog::new()).unwrap_err();
    assert_eq!(error.code, "CND-FRM-057");
}

#[test]
fn select_specialization_keeps_the_exact_predicate_but_outputs_the_retained_item() {
    let checked = check_syntax_document(
        &parse_syntax_document(SELECT_SOURCE),
        &StartupCatalog::new(),
    )
    .unwrap();
    let select = checked
        .plots
        .iter()
        .find(|plot| plot.name.starts_with("flow/select["))
        .unwrap();
    let activation = select.gears[0].activation.as_ref().unwrap();
    assert_eq!(
        activation.mode,
        crate::ActivationSyntax::Select {
            maximum_items: crate::ActivationCapacity::Exact(4)
        }
    );
    assert_eq!(
        activation.input.value_kind.as_str(),
        conduit_core::TEXT_INFO_ID
    );
    assert_eq!(
        activation.output.value_kind.as_str(),
        conduit_core::BOOL_INFO_ID
    );

    let expanded =
        expand_canonical_plot_for_authoring(&checked, &select.name, &ProfileCatalog::new())
            .unwrap()
            .expanded;
    assert_eq!(expanded.gears[0].kind_id.as_str(), "flow/select");
    assert_eq!(
        expanded.gears[0].inputs[0].value_kind.as_str(),
        conduit_core::TEXT_INFO_ID
    );
    assert_eq!(expanded.gears[0].outputs[0].port_id.as_str(), "selected");
    assert_eq!(
        expanded.gears[0].outputs[0].value_kind.as_str(),
        conduit_core::TEXT_INFO_ID
    );
    assert_eq!(
        expanded.activations[0].output.value_kind.as_str(),
        conduit_core::BOOL_INFO_ID
    );
    expanded.validate_expansion().unwrap();
}

#[test]
fn select_refuses_non_boolean_predicates_without_truthiness_coercion() {
    let source = SELECT_SOURCE.replace("accepted: Boolean", "accepted: Text");
    let error =
        check_syntax_document(&parse_syntax_document(&source), &StartupCatalog::new()).unwrap_err();
    assert_eq!(error.code, "CND-FRM-063");
}

#[test]
fn fold_retains_exact_initial_and_two_input_combine_truth() {
    let checked =
        check_syntax_document(&parse_syntax_document(FOLD_SOURCE), &StartupCatalog::new()).unwrap();
    let fold = checked
        .plots
        .iter()
        .find(|plot| plot.name == "flow/fold-integers")
        .unwrap();
    let activation = fold.gears[0].activation.as_ref().unwrap();
    assert!(matches!(
        activation.mode,
        crate::ActivationSyntax::Fold { .. }
    ));
    assert_eq!(activation.input.port_id.as_str(), "item");
    assert_eq!(
        activation
            .accumulator_input
            .as_ref()
            .unwrap()
            .port_id
            .as_str(),
        "accumulator"
    );
    assert_eq!(activation.output.port_id.as_str(), "combined");
    assert_eq!(
        activation.initial_accumulator,
        Some(crate::CanonicalStartupValue::PlotParameter(
            "initial".into()
        ))
    );

    let expanded = crate::expand_canonical_plot(&checked, "main", &ProfileCatalog::new()).unwrap();
    assert_eq!(expanded.gears[0].kind_id.as_str(), "flow/fold");
    assert_eq!(
        expanded.gears[0].inputs[0].temporal,
        conduit_core::PortTemporal::Flow { closes: true }
    );
    assert_eq!(
        expanded.gears[0].outputs[0].temporal,
        conduit_core::PortTemporal::Value
    );
    assert!(expanded.activations[0].accumulator_input.is_some());
    assert_eq!(
        expanded.activations[0].initial_accumulator,
        Some(crate::CanonicalStartupValue::Literal("7".into()))
    );
    assert_eq!(
        expanded.activations[0].initial_accumulator_bytes,
        Some(7_u64.to_le_bytes().to_vec())
    );
    expanded.validate_expansion().unwrap();

    let mut unresolved = expanded.clone();
    unresolved.activations[0].initial_accumulator = Some(
        crate::CanonicalStartupValue::PlotParameter("initial".into()),
    );
    assert!(unresolved.validate_expansion().is_err());
}

#[test]
fn fold_refuses_a_unary_combine_plot() {
    let source = FOLD_SOURCE.replace(
        ">> accumulator: U64 <= 28B\n >> item: U64 <= 28B\n combined: U64 <= 28B >>",
        ">> item: U64 <= 28B\n combined: U64 <= 28B >>",
    );
    let error =
        check_syntax_document(&parse_syntax_document(&source), &StartupCatalog::new()).unwrap_err();
    assert_eq!(error.code, "CND-FRM-064");
}

#[test]
fn scan_retains_exact_initial_and_two_input_combine_truth() {
    let checked =
        check_syntax_document(&parse_syntax_document(SCAN_SOURCE), &StartupCatalog::new()).unwrap();
    let scan = checked
        .plots
        .iter()
        .find(|plot| plot.name == "flow/scan-integers")
        .unwrap();
    let activation = scan.gears[0].activation.as_ref().unwrap();
    assert!(matches!(
        activation.mode,
        crate::ActivationSyntax::Scan { .. }
    ));
    assert_eq!(activation.input.port_id.as_str(), "item");
    assert_eq!(
        activation
            .accumulator_input
            .as_ref()
            .unwrap()
            .port_id
            .as_str(),
        "accumulator"
    );
    assert_eq!(activation.output.port_id.as_str(), "combined");
    assert_eq!(
        activation.initial_accumulator,
        Some(crate::CanonicalStartupValue::PlotParameter(
            "initial".into()
        ))
    );
    assert_eq!(activation.initial_accumulator_bytes, None);

    let expanded = crate::expand_canonical_plot(&checked, "main", &ProfileCatalog::new()).unwrap();
    assert_eq!(expanded.gears[0].kind_id.as_str(), "flow/scan");
    assert_eq!(expanded.gears[0].inputs[0].port_id.as_str(), "item");
    assert_eq!(expanded.gears[0].outputs[0].port_id.as_str(), "combined");
    assert_eq!(
        expanded.gears[0].inputs[0].temporal,
        conduit_core::PortTemporal::Flow { closes: true }
    );
    assert_eq!(
        expanded.gears[0].outputs[0].temporal,
        conduit_core::PortTemporal::Flow { closes: true }
    );
    assert!(expanded.activations[0].accumulator_input.is_some());
    assert_eq!(
        expanded.activations[0].initial_accumulator,
        Some(crate::CanonicalStartupValue::Literal("7".into()))
    );
    assert_eq!(
        expanded.activations[0].initial_accumulator_bytes,
        Some(7_u64.to_le_bytes().to_vec())
    );
    expanded.validate_expansion().unwrap();
}

#[test]
fn scan_refuses_a_unary_combine_plot_instead_of_faking_unary_activation() {
    let source = SCAN_SOURCE.replace(
        ">> accumulator: U64 <= 28B\n >> item: U64 <= 28B\n combined: U64 <= 28B >>",
        ">> item: U64 <= 28B\n combined: U64 <= 28B >>",
    );
    let error =
        check_syntax_document(&parse_syntax_document(&source), &StartupCatalog::new()).unwrap_err();
    assert_eq!(error.code, "CND-FRM-065");
}

#[test]
fn one_authored_fold_specializes_two_exact_u16_capacities() {
    let source = FOLD_SOURCE
        .replace("initial: U64", "initial: U64\n capacity: U16")
        .replace("maximum-items = 4", "maximum-items = capacity")
        .replace(
            "folded: flow/fold-integers(initial = 7)",
            "small: flow/fold-integers(initial = 7, capacity = 3)\n large: flow/fold-integers(initial = 7, capacity = 64)",
        );
    let checked =
        check_syntax_document(&parse_syntax_document(&source), &StartupCatalog::new()).unwrap();
    let expanded = crate::expand_canonical_plot(&checked, "main", &ProfileCatalog::new()).unwrap();
    expanded.validate_expansion().unwrap();
    let capacities = expanded
        .activations
        .iter()
        .map(|activation| {
            (
                activation.owner_gear_id.as_str(),
                activation.mode.maximum_items(),
            )
        })
        .collect::<alloc::collections::BTreeMap<_, _>>();
    assert_eq!(capacities.get("main/small/folder"), Some(&Some(3)));
    assert_eq!(capacities.get("main/large/folder"), Some(&Some(64)));

    let zero = source.replace("capacity = 3", "capacity = 0");
    let checked =
        check_syntax_document(&parse_syntax_document(&zero), &StartupCatalog::new()).unwrap();
    assert!(crate::expand_canonical_plot(&checked, "main", &ProfileCatalog::new()).is_err());

    for invalid in [
        source.replace("capacity = 3", "capacity = 65536"),
        source.replace("capacity: U16", "capacity: U64"),
        source.replace("maximum-items = capacity", "maximum-items = items"),
    ] {
        assert!(
            check_syntax_document(&parse_syntax_document(&invalid), &StartupCatalog::new())
                .is_err()
        );
    }
}

#[test]
fn fixed_collection_type_specializes_activation_extent_before_expansion() {
    let source = format!(
        "type Vector<N: U16> = collection U64 = N\ntype Small = Vector<3>\ntype Large = Vector<64>\ntype Varying = sequence U64 in 1..=64\n{}",
        FOLD_SOURCE
            .replace("initial: U64", "initial: U64\n samples: type")
            .replace("maximum-items = 4", "maximum-items = extent(samples)")
            .replace(
                "folded: flow/fold-integers(initial = 7)",
                "small: flow/fold-integers(initial = 7, samples = Small)\n large: flow/fold-integers(initial = 7, samples = Large)",
            )
    );
    let catalog = StartupCatalog::new();
    let checked = check_syntax_document(&parse_syntax_document(&source), &catalog).unwrap();
    let expanded = crate::expand_canonical_plot(&checked, "main", &ProfileCatalog::new()).unwrap();
    expanded.validate_expansion().unwrap();
    for (path, expected) in [("main/small/folder", 3), ("main/large/folder", 64)] {
        let activation = expanded
            .activations
            .iter()
            .find(|activation| activation.owner_gear_id.as_str() == path)
            .unwrap();
        assert_eq!(activation.mode.maximum_items(), Some(expected));
    }
    for wrong in ["Varying", "U64"] {
        let source = source.replace("samples = Small", &format!("samples = {wrong}"));
        let refusal = check_syntax_document(&parse_syntax_document(&source), &catalog).unwrap_err();
        assert_eq!(refusal.code, "CND-FRM-062");
        assert!(refusal.message.contains("positive fixed collection Type"));
        assert!(refusal.span.end > refusal.span.start);
    }
}

#[test]
fn text_map_uses_the_exact_collection_extent_with_existing_behavior_parameters() {
    let source = format!(
        "type TextBatch = collection Text = 3\n{}",
        SOURCE
            .replace(" item: type\n", " item: type\n batch: type\n")
            .replace("maximum-items = 4", "maximum-items = extent(batch)")
            .replace(
                "item = Text, result",
                "item = Text, batch = TextBatch, result"
            )
    );
    let checked =
        check_syntax_document(&parse_syntax_document(&source), &StartupCatalog::new()).unwrap();
    let expanded = crate::expand_canonical_plot(&checked, "main", &ProfileCatalog::new()).unwrap();
    expanded.validate_expansion().unwrap();
    let [activation] = expanded.activations.as_slice() else {
        panic!("one bounded text map");
    };
    assert_eq!(activation.mode.maximum_items(), Some(3));
    assert_eq!(activation.input.value_kind.as_str(), "value/text");
    assert_eq!(activation.output.value_kind.as_str(), "value/text");
    assert_eq!(activation.selected_plot, "text/normalize");
}
