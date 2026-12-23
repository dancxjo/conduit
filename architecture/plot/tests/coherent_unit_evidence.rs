//! Check and expand ordinary Unit requests, then inspect the exact conversion
//! prepared from their sealed values. This is preparation proof only.
use conduit_core::{ConfigurationValue, DefinitionScalar, UnitDefinition};
use conduit_plot::{
    check_syntax_document, checked_physical_catalog_for_document, dimension_operation,
    expand_canonical_plot_for_authoring, parse_syntax_document, ProfileCatalog, StartupCatalog,
};

const SAMPLE: &str = r#"plot specimen (
    massdim: Dimension >>
    lengthdim: Dimension >>
    timedim: Dimension >>
    energydim: Dimension >>
) {
    weight: units/dimension(source = g)
    distance: units/dimension(source = m)
    duration: units/dimension(source = s)
    energy: units/dimension(source = J)
    weight.dimension >> massdim
    distance.dimension >> lengthdim
    duration.dimension >> timedim
    energy.dimension >> energydim
}."#;

#[test]
fn expanded_unit_requests_prepare_one_exact_source_pinned_witness() {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    dimension_operation::install(&mut startup, &mut profile).unwrap();
    let mut identities = Vec::new();
    let mut law = None;
    for (mass, target, exponent) in [("g", "J", -3), ("kg", "J", 0), ("g", "mJ", 0)] {
        let source = SAMPLE
            .replace("= g)", &format!("= {mass})"))
            .replace("= J)", &format!("= {target})"));
        let doc = parse_syntax_document(&source);
        let catalog = checked_physical_catalog_for_document(&doc, &startup).unwrap();
        let checked = check_syntax_document(&doc, &catalog).unwrap();
        let expansion =
            expand_canonical_plot_for_authoring(&checked, "specimen", &profile).unwrap();
        let graph = &expansion.expanded;
        graph.validate_source_provenance().unwrap();
        assert_eq!(graph.source_document_id, doc.source_document_id());
        assert_eq!(graph.checked_plot_id, checked.plots[0].checked_plot_id);
        for (previous_source, previous_expansion) in &identities {
            assert_ne!(previous_source, &graph.source_document_id);
            assert_ne!(previous_expansion, &graph.expanded_plot_id);
        }
        identities.push((
            graph.source_document_id.clone(),
            graph.expanded_plot_id.clone(),
        ));
        let unit = |name: &str| -> UnitDefinition {
            let origin = graph
                .provenance
                .iter()
                .find(|p| p.source_gear == name)
                .unwrap();
            let gear = graph
                .gears
                .iter()
                .find(|g| g.gear_id.as_str() == origin.gear_id)
                .unwrap();
            let ConfigurationValue::Unit(value) = &gear.configuration[0].value else {
                panic!("expected Unit")
            };
            let dimension =
                dimension_operation::prepare(gear.kind_id.as_str(), &gear.configuration).unwrap();
            assert_eq!(dimension.definition(), value.value().dimension());
            value.value().definition()
        };
        let inputs = [
            unit("weight"),
            unit("distance"),
            unit("distance"),
            unit("duration"),
            unit("duration"),
        ];
        let conversion = catalog
            .prepare_coherent_conversion("J", &inputs, unit("energy"))
            .unwrap();
        let witness = conversion.witness();
        assert_eq!(law.get_or_insert(witness.identity()), &witness.identity());
        assert_eq!(
            conversion.source().source_document_id,
            parse_syntax_document(conduit_core::BUILTIN_PHYSICAL_SOURCE).source_document_id()
        );
        assert_eq!(conversion.source().declaration_symbol, "J");
        assert_eq!(conversion.output().symbol(), target);
        assert_eq!(
            witness
                .factors()
                .iter()
                .map(|(u, d)| (u.symbol(), *d))
                .collect::<Vec<_>>(),
            [
                ("kg", false),
                ("m", false),
                ("m", false),
                ("s", true),
                ("s", true)
            ]
        );
        for n in [1, 7] {
            let result = conversion
                .convert(DefinitionScalar::new(n, 1, 0).unwrap())
                .unwrap();
            assert!(result.equivalent(DefinitionScalar::new(n, 1, exponent).unwrap()));
        }
    }
}

#[test]
fn malformed_basis_and_origin_chains_refuse_at_the_authored_declaration() {
    const HEADER: &str = "type Effort = quantity { dimension: { mass: 1, length: 2, time: -2 } }\n";
    for (body, reason) in [
        ("unit distant : Distance = { reference: origin(remote), scale: 1 }\nunit workx : Effort = { reference: origin, scale: 1, coherent: kg * m * distant / s / s }", "independent anchors"),
        ("unit workx : Effort = { reference: origin, scale: 1, coherent: kg * K * m / s / s }", "linear basis"),
        ("unit workx : Effort = { reference: J, scale: 1 }", "another quantity family"),
        ("unit aa : Effort = { reference: bb, scale: 1 }\nunit bb : Effort = { reference: aa, scale: 1 }", "cycle"),
        ("unit large : Effort = { reference: origin, scale: 99999999999999999999 }\nunit workx : Effort = { reference: large, scale: 99999999999999999999 }", "Overflow"),
        ("unit workx : Effort = { reference: origin, scale: 1, coherent: kg * m * m / s / s * m / m * m / m * m / m * m / m * m / m * m / m }", "16 factors"),
    ] {
        let source = format!("{HEADER}{body}");
        let doc = parse_syntax_document(&source);
        assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
        let error = checked_physical_catalog_for_document(&doc, &StartupCatalog::new()).unwrap_err();
        assert!(error.message.contains(reason), "{error:?}");
        assert!(error.span.start >= HEADER.len() && error.span.start < error.span.end && error.span.end <= source.len(), "{error:?}");
    }
}

#[test]
fn identical_capsules_do_not_transfer_a_law_between_catalogues() {
    use conduit_core::{BUILTIN_GRAM, BUILTIN_METER, BUILTIN_SECOND};
    use conduit_plot::{parse_checked_physical_value, CanonicalStartupValue};
    let declarations = "type Effort = quantity { dimension: { mass: 1, length: 2, time: -2 } }\nunit workx : Effort = { reference: origin, scale: 1, coherent: kg * m * m / s / s }";
    let catalogue = |src: &str| {
        checked_physical_catalog_for_document(&parse_syntax_document(src), &StartupCatalog::new())
            .unwrap()
    };
    let base = catalogue(declarations);
    let changed = catalogue(&declarations.replace("kg *", "g *"));
    let absent = catalogue(&declarations.replace(", coherent: kg * m * m / s / s", ""));
    let target = |catalog: &StartupCatalog| {
        let Some(CanonicalStartupValue::Unit(value)) =
            parse_checked_physical_value("workx", None, catalog).unwrap()
        else {
            panic!("expected Unit")
        };
        value.value().definition()
    };
    let output = target(&base);
    assert_eq!(output, target(&changed));
    assert_eq!(output, target(&absent));
    let inputs = [
        BUILTIN_GRAM,
        BUILTIN_METER,
        BUILTIN_METER,
        BUILTIN_SECOND,
        BUILTIN_SECOND,
    ];
    let original = base
        .prepare_coherent_conversion("workx", &inputs, output)
        .unwrap();
    let revised = changed
        .prepare_coherent_conversion("workx", &inputs, output)
        .unwrap();
    assert_ne!(original.witness().identity(), revised.witness().identity());
    assert_ne!(
        original.source().source_document_id,
        revised.source().source_document_id
    );
    assert!(absent
        .prepare_coherent_conversion("workx", &inputs, output)
        .is_none());
    let one = DefinitionScalar::new(1, 1, 0).unwrap();
    assert!(revised.convert(one).unwrap().equivalent(one));
    assert!(original
        .convert(one)
        .unwrap()
        .equivalent(DefinitionScalar::new(1, 1, -3).unwrap()));
}
