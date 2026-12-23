use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ProfileCatalog,
};
use patchbay_graph::PatchbayGraph;

#[test]
fn container_spelling_preserves_patchbay_port_contracts() {
    let authored = "type Samples = collection<U16, 3>\n\
        type History = sequence<U16, 3>\n\
        plot main (\n >> samples: Samples\n >> history: History\n samples-out: Samples >>\n history-out: History >>\n) {\n samples >> (.) >> samples-out\n history >> (.) >> history-out\n}\n";
    let legacy = authored
        .replace("collection<U16, 3>", "collection U16 = 3")
        .replace("sequence<U16, 3>", "sequence U16 <= 3");
    let catalog = ProfileCatalog::new();
    let startup = catalog.startup_catalog().unwrap();
    let project = |text| {
        let checked = check_syntax_document(&parse_syntax_document(text), &startup).unwrap();
        let expanded = expand_canonical_plot_for_authoring(&checked, "main", &catalog).unwrap();
        PatchbayGraph::from_authoring(&expanded).unwrap()
    };

    let authored_graph = project(authored);
    let legacy_graph = project(&legacy);
    assert_ne!(
        authored_graph.source_document_id,
        legacy_graph.source_document_id
    );
    assert_eq!(authored_graph.checked_plot_id, legacy_graph.checked_plot_id);
    assert_eq!(authored_graph.front_inputs, legacy_graph.front_inputs);
    assert_eq!(authored_graph.front_outputs, legacy_graph.front_outputs);
    let [samples, history] = authored_graph.front_inputs.as_slice() else {
        panic!("expected exact samples and bounded history ports");
    };
    assert_ne!(samples.descriptor.value_kind, history.descriptor.value_kind);

    for (graph, text) in [
        (&authored_graph, authored),
        (&legacy_graph, legacy.as_str()),
    ] {
        for route in [
            "samples >> (.) >> samples-out",
            "history >> (.) >> history-out",
        ] {
            assert!(graph.cords.iter().any(|cord| {
                cord.source_origin.as_ref().is_some_and(|origin| {
                    origin.source_document_id == graph.source_document_id
                        && text[origin.source_span.start..origin.source_span.end].contains(route)
                })
            }));
        }
    }
}
