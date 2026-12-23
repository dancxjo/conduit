use conduit_core::{
    kind_id, port_id, CapabilityLimits, ConnectionTrack, Kind, PortDescriptor, PortDirection,
    PortTemporal,
};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot, parse_syntax_document,
    validate_connection_contract, ProfileCatalog,
};
use patchbay_graph::{PatchbayGraph, PatchbayPortCompatibility};

fn port(direction: PortDirection, kind: &str, temporal: PortTemporal) -> PortDescriptor {
    PortDescriptor {
        port_id: port_id("port"),
        value_kind: kind_id(kind),
        direction,
        temporal,
        abnormal_kind: None,
    }
}

fn catalog(source: &PortDescriptor, sink: &PortDescriptor) -> ProfileCatalog {
    let mut catalog = ProfileCatalog::new();
    for (name, input, output) in [
        ("test/source", vec![], vec![source.clone()]),
        ("test/sink", vec![sink.clone()], vec![]),
    ] {
        catalog
            .insert_kind(Kind {
                kind_id: kind_id(name),
                kind_contract_revision: "test@1".into(),
                startup_parameters: vec![],
                shorthand: None,
                inputs: input,
                outputs: output,
                configuration: vec![],
                semantic_laws: vec![],
                limits: CapabilityLimits {
                    max_active_instances: 1,
                    max_queue_items: 1,
                    max_queue_bytes: 64,
                },
            })
            .unwrap();
    }
    catalog
}

#[test]
fn cord_identity_survives_insertion_and_reordering() {
    let source = port(PortDirection::Output, "value/count", PortTemporal::Value);
    let sink = port(PortDirection::Input, "value/count", PortTemporal::Value);
    let catalog = catalog(&source, &sink);
    let startup = catalog.startup_catalog().unwrap();
    let graph = |cords: &str| {
        let text = format!(
            "plot main {{\n source: test/source\n sink: test/sink\n other: test/sink\n {cords}\n}}\n"
        );
        let checked = check_syntax_document(&parse_syntax_document(&text), &startup).unwrap();
        PatchbayGraph::from_expanded(&expand_canonical_plot(&checked, "main", &catalog).unwrap())
            .unwrap()
    };
    let original = graph("source.port >> sink.port");
    let identity = &original.cords[0].identity;
    for text in [
        "source.port >> other.port\n source.port >> sink.port",
        "source.port >> sink.port\n source.port >> other.port",
    ] {
        let changed = graph(text);
        let retained = changed
            .cords
            .iter()
            .find(|cord| {
                cord.source_port == original.cords[0].source_port
                    && cord.sink_port == original.cords[0].sink_port
            })
            .unwrap();
        assert_eq!(&retained.identity, identity);
        assert_ne!(changed.cords[0].identity, changed.cords[1].identity);
    }
}

#[test]
fn payload_matrix_has_exact_source_checker_parity() {
    let temporal = [
        PortTemporal::Value,
        PortTemporal::Current,
        PortTemporal::Flow { closes: true },
        PortTemporal::Flow { closes: false },
    ];
    for source_time in temporal {
        for sink_time in temporal {
            for sink_kind in ["value/count", "value/text"] {
                let source = port(PortDirection::Output, "value/count", source_time);
                let sink = port(PortDirection::Input, sink_kind, sink_time);
                let catalog = catalog(&source, &sink);
                let startup = catalog.startup_catalog().unwrap();
                let text = "plot main {\n source: test/source\n sink: test/sink\n}\n";
                let checked =
                    check_syntax_document(&parse_syntax_document(text), &startup).unwrap();
                let expanded = expand_canonical_plot(&checked, "main", &catalog).unwrap();
                let graph = PatchbayGraph::from_expanded(&expanded).unwrap();
                let source_id = &graph
                    .gears
                    .iter()
                    .find(|gear| gear.kind_id.as_str() == "test/source")
                    .unwrap()
                    .outputs[0]
                    .identity;
                let sink_id = &graph
                    .gears
                    .iter()
                    .find(|gear| gear.kind_id.as_str() == "test/sink")
                    .unwrap()
                    .inputs[0]
                    .identity;
                let tool = graph.connection_compatibility(source_id, sink_id);
                let connected = text.replace("\n}", "\n source.port >> sink.port\n}");
                let checked =
                    check_syntax_document(&parse_syntax_document(&connected), &startup).unwrap();
                let source_result = expand_canonical_plot(&checked, "main", &catalog);
                assert_eq!(
                    tool == PatchbayPortCompatibility::Compatible,
                    source_result.is_ok()
                );
                assert_eq!(
                    validate_connection_contract(&source, &sink, ConnectionTrack::Payload).is_ok(),
                    source_result.is_ok()
                );
            }
        }
    }
}

#[test]
fn projected_terminal_tracks_use_the_exact_checker_contract() {
    for (track, suffix, sink_kind) in [
        (ConnectionTrack::NormalClose, "|", "value/empty"),
        (ConnectionTrack::Quiescence, ";", "value/empty"),
        (ConnectionTrack::AbnormalTerminal, "!", "value/bool"),
    ] {
        let mut source = port(
            PortDirection::Output,
            "value/count",
            PortTemporal::Flow { closes: true },
        );
        source.abnormal_kind = Some(kind_id("value/bool"));
        for accepted in [true, false] {
            let sink = port(
                PortDirection::Input,
                if accepted { sink_kind } else { "value/text" },
                PortTemporal::Value,
            );
            let catalog = catalog(&source, &sink);
            let startup = catalog.startup_catalog().unwrap();
            let text = format!("plot main {{\n source: test/source\n sink: test/sink\n source.port{suffix} >> sink.port\n}}\n");
            let checked = check_syntax_document(&parse_syntax_document(&text), &startup).unwrap();
            let expanded = expand_canonical_plot(&checked, "main", &catalog);
            assert_eq!(expanded.is_ok(), accepted);
            assert_eq!(
                validate_connection_contract(&source, &sink, track).is_ok(),
                accepted
            );
            if let Ok(expanded) = expanded {
                assert!(PatchbayGraph::from_expanded(&expanded).is_ok());
            }
        }
    }
}

#[test]
fn fore_boundaries_follow_source_binding_law_not_internal_cord_law() {
    let source = port(PortDirection::Output, "value/count", PortTemporal::Value);
    let sink = port(
        PortDirection::Input,
        "value/count",
        PortTemporal::Flow { closes: false },
    );
    let catalog = catalog(&source, &sink);
    let startup = catalog.startup_catalog().unwrap();
    let text = "plot main (\n >> input: Count\n) {\n sink: test/sink\n input >> sink.port\n}\n";
    let checked = check_syntax_document(&parse_syntax_document(text), &startup).unwrap();
    let authoring =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, "main", &catalog).unwrap();
    let mut graph = PatchbayGraph::from_authoring(&authoring).unwrap();
    graph.cords.clear();
    assert_eq!(
        graph.connection_compatibility(
            &graph.front_inputs[0].identity,
            &graph.gears[0].inputs[0].identity
        ),
        PatchbayPortCompatibility::Compatible,
    );
    assert!(validate_connection_contract(&source, &sink, ConnectionTrack::Payload).is_err());
}

#[test]
fn cord_source_origin_is_exact_and_corruption_is_refused() {
    let catalog = catalog(
        &port(PortDirection::Output, "value/count", PortTemporal::Value),
        &port(PortDirection::Input, "value/count", PortTemporal::Value),
    );
    let source =
        "plot main {\n source: test/source\n sink: test/sink\n source.port >> sink.port\n}\n";
    let checked = check_syntax_document(
        &parse_syntax_document(source),
        &catalog.startup_catalog().unwrap(),
    )
    .unwrap();
    let mut expanded = expand_canonical_plot(&checked, "main", &catalog).unwrap();
    let graph = PatchbayGraph::from_expanded(&expanded).unwrap();
    let origin = graph.cords[0].source_origin.as_ref().unwrap();
    assert_eq!(origin.source_document_id, checked.source_document_id);
    assert_eq!(origin.checked_plot_id, checked.plots[0].checked_plot_id);
    assert_eq!(
        &source[origin.source_span.start..origin.source_span.end],
        "source.port >> sink.port"
    );
    assert_eq!(
        origin.origin,
        conduit_plot::ExpandedConnectionOrigin::CordStages
    );
    expanded.connection_provenance[0].source_span.start += 1;
    assert_eq!(
        PatchbayGraph::from_expanded(&expanded).unwrap_err(),
        patchbay_graph::PatchbayGraphError::InvalidSourceProvenance
    );
}

#[test]
fn root_boundary_cords_keep_caller_declarations_through_child_expansion() {
    let catalog = catalog(
        &port(PortDirection::Output, "value/count", PortTemporal::Value),
        &port(PortDirection::Input, "value/count", PortTemporal::Value),
    );
    let text = "plot helper (\n >> value: Count\n) {\n sink: test/sink\n value >> sink.port\n}\nplot main (\n input: Count >> output: Count\n) {\n child: helper\n source: test/source\n input >> child.value\n source.port >> output\n}\n";
    let checked = check_syntax_document(
        &parse_syntax_document(text),
        &catalog.startup_catalog().unwrap(),
    )
    .unwrap();
    let mut authoring =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, "main", &catalog).unwrap();
    let graph = PatchbayGraph::from_authoring(&authoring).unwrap();
    assert_eq!(graph.cords.len(), 2);
    let mut declarations = Vec::new();
    for cord in &graph.cords {
        let origin = cord.source_origin.as_ref().unwrap();
        assert_eq!(
            origin.source_document_id,
            authoring.expanded.source_document_id
        );
        assert_eq!(origin.checked_plot_id, authoring.expanded.checked_plot_id);
        assert_eq!(origin.plot_path, ["main"]);
        declarations.push(&text[origin.source_span.start..origin.source_span.end]);
    }
    declarations.sort();
    assert_eq!(
        declarations,
        ["input >> child.value", "source.port >> output"]
    );
    authoring.input_bindings[0]
        .source_origin
        .as_mut()
        .unwrap()
        .source_span
        .start += 1;
    assert_eq!(
        PatchbayGraph::from_authoring(&authoring).unwrap_err(),
        patchbay_graph::PatchbayGraphError::InvalidSourceProvenance
    );
}

#[test]
fn invocation_definitions_preserve_the_ordinary_cord_source_mapping() {
    let source = "plot main (\n >> sample: U32\n result: U32 >>\n) = (next = . + 1; next * next)\n";
    let syntax = parse_syntax_document(source);
    let catalog = ProfileCatalog::new();
    let checked = check_syntax_document(&syntax, &catalog.startup_catalog().unwrap()).unwrap();
    let expanded =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, "main", &catalog).unwrap();
    let graph = PatchbayGraph::from_authoring(&expanded).unwrap();

    let [gear] = graph.gears.as_slice() else {
        panic!("one pure Gear for the complete expression");
    };
    assert_eq!(
        gear.kind_contract_revision.as_str(),
        "conduitese/pure-expression-operation@1"
    );
    assert_eq!(gear.inputs.len(), 1);
    assert_eq!(gear.outputs.len(), 1);
    assert_eq!(graph.front_inputs[0].descriptor.port_id, port_id("sample"));
    assert_eq!(graph.front_outputs[0].descriptor.port_id, port_id("result"));
    assert!(graph.cords.iter().any(|cord| {
        cord.source_origin.as_ref().is_some_and(|origin| {
            origin.source_document_id == checked.source_document_id
                && source[origin.source_span.start..origin.source_span.end]
                    .contains("next = . + 1; next * next")
        })
    }));
}
