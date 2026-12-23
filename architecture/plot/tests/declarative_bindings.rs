use conduit_core::ConfigurationValue;
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, format_syntax,
    parse_syntax_document, PortableExpressionProgram, PreparedPortableExpressionEvaluator,
    ProfileCatalog, StartupCatalog,
};

#[test]
fn definitions_keep_the_same_checked_identity_and_explicit_cord_mapping() {
    let source = "plot consecutive-product (\n factor: U32 = 1\n >> sample: U32 in 0..=100\n result: U32 >>\n) = (\n next = . + factor;\n square = next * next;\n square - next\n)\n";
    let legacy = source
        .replace("next = . + factor;", "let next = . + factor")
        .replace("square = next * next;", "let square = next * next")
        .replace(" square - next", " in square - next");
    let startup = StartupCatalog::new();
    let profiles = ProfileCatalog::new();
    let syntax = parse_syntax_document(source);
    assert_eq!(syntax.round_trip(), source);
    let checked = check_syntax_document(&syntax, &startup).unwrap();
    let old = check_syntax_document(&parse_syntax_document(&legacy), &startup).unwrap();
    assert_ne!(checked.source_document_id, old.source_document_id);
    assert_eq!(
        checked.plots[0].checked_plot_id,
        old.plots[0].checked_plot_id
    );
    assert_eq!(
        checked.plots[0].startup_parameters,
        old.plots[0].startup_parameters
    );

    let mapping = &checked.source_sugar_expansions[0];
    let replacement = mapping.canonical_replacement.as_ref().unwrap();
    assert!(replacement.contains("sample >> ("));
    assert!(replacement.contains("next = . + factor;"));
    assert!(replacement.contains(") >> result"));
    assert!(source[mapping.source_span.start..mapping.source_span.end]
        .contains("square = next * next;"));

    let formatted = format_syntax(source, &startup).unwrap();
    assert_eq!(format_syntax(&formatted, &startup).unwrap(), formatted);
    let formatted = check_syntax_document(&parse_syntax_document(&formatted), &startup).unwrap();
    assert_eq!(
        formatted.plots[0].checked_plot_id,
        checked.plots[0].checked_plot_id
    );

    let expand = |document| {
        expand_canonical_plot_for_authoring(document, "consecutive-product", &profiles).unwrap()
    };
    let new = expand(&checked);
    let old = expand(&old);
    assert_eq!(new.expanded.gears, old.expanded.gears);
    assert_eq!(new.expanded.connections, old.expanded.connections);
    let ConfigurationValue::Text(encoded) = &new.expanded.gears[0].configuration[0].value else {
        panic!("pure expression program");
    };
    let program = PortableExpressionProgram::from_canonical_hex(encoded).unwrap();
    let mut evaluator = PreparedPortableExpressionEvaluator::new(&program).unwrap();
    for value in [0_u32, 3, 100] {
        assert_eq!(
            evaluator.evaluate(&value.to_le_bytes()).unwrap(),
            ((value + 1) * value).to_le_bytes()
        );
    }
}

#[test]
fn definitions_and_legacy_bindings_produce_the_same_filter_program() {
    const SOURCE: &str = include_str!("../../../semantics/audio/dsp/one-pole.conduit");
    let legacy = SOURCE
        .replace(
            "previous = !.reset ? .history : 0;",
            "let previous = !.reset ? .history : 0",
        )
        .replace("low = (.sample", "let low = (.sample")
        .replace("/ 16384;", "/ 16384")
        .replace(
            "difference = .sample - low;",
            "let difference = .sample - low",
        )
        .replace("OnePoleOutcome.samples({", "in OnePoleOutcome.samples({");
    assert_ne!(
        parse_syntax_document(SOURCE).source_document_id(),
        parse_syntax_document(&legacy).source_document_id()
    );
    let programs = [SOURCE, &legacy].map(|source| {
        let syntax = parse_syntax_document(source);
        assert_eq!(syntax.round_trip(), source);
        let checked = check_syntax_document(&syntax, &StartupCatalog::new()).unwrap();
        let expanded =
            expand_canonical_plot_for_authoring(&checked, "dsp/one-pole", &ProfileCatalog::new())
                .unwrap();
        let [gear] = expanded.expanded.gears.as_slice() else {
            panic!("one filter Gear");
        };
        gear.configuration.clone()
    });
    assert_eq!(programs[0], programs[1]);
}

#[test]
fn heron_uses_f64_definitions_with_checked_triangle_sides() {
    use conduit_core::{
        StructuredFieldValue, StructuredInfoTypeShape, StructuredInfoValue,
        StructuredInfoValueShape,
    };

    let source = include_str!("fixtures/triangle-area.conduit");
    let startup = StartupCatalog::new();
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let expanded =
        expand_canonical_plot_for_authoring(&checked, "triangle-area", &ProfileCatalog::new())
            .unwrap();
    let [gear] = expanded.expanded.gears.as_slice() else {
        panic!("one pure expression Gear");
    };
    let ConfigurationValue::Text(encoded) = &gear.configuration[0].value else {
        panic!("pure expression program");
    };
    let program = PortableExpressionProgram::from_canonical_hex(encoded).unwrap();
    let StructuredInfoTypeShape::Record { fields, .. } = program.input_type.shape() else {
        panic!("triangle sides");
    };
    let encode = |sides: [f32; 3]| {
        let values = fields
            .iter()
            .zip(sides)
            .map(|(field, side)| {
                let side = StructuredInfoValue::leaf(
                    field.value_type().clone(),
                    side.to_le_bytes().to_vec(),
                )
                .unwrap();
                StructuredFieldValue::new(field.name(), side).unwrap()
            })
            .collect();
        StructuredInfoValue::record(program.input_type.clone(), values)
            .unwrap()
            .canonical_bytes()
            .unwrap()
    };

    let mut evaluator = PreparedPortableExpressionEvaluator::new(&program).unwrap();
    let result = evaluator.evaluate(&encode([3.0, 4.0, 5.0])).unwrap();
    let result = StructuredInfoValue::from_canonical_bytes(result).unwrap();
    let StructuredInfoValueShape::Variant {
        tag: "measured",
        payload,
    } = result.shape()
    else {
        panic!("measured area");
    };
    assert_eq!(
        payload.shape(),
        StructuredInfoValueShape::Leaf(&6.0_f64.to_le_bytes())
    );

    let outside = evaluator.evaluate(&encode([2.0, 4.0, 5.0])).unwrap();
    let outside = StructuredInfoValue::from_canonical_bytes(outside).unwrap();
    assert!(matches!(
        outside.shape(),
        StructuredInfoValueShape::Variant {
            tag: "outside_domain",
            ..
        }
    ));
    assert!(evaluator.evaluate(&encode([f32::NAN, 4.0, 5.0])).is_err());
}
