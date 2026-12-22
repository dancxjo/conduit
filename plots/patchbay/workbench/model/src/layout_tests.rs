use patchbay_application::PatchbayLayout;
use patchbay_graph::PatchbayGraph;
use std::path::PathBuf;

use crate::PlotEditor;

#[test]
fn movement_grouping_and_round_trip_never_change_graph_identity() {
    let editor = PlotEditor::from_source(
        PathBuf::from("count.conduit"),
        include_str!("../../../../../plots/count/main.conduit").into(),
    )
    .unwrap();
    let graph = PatchbayGraph::from_expanded(&editor.expand_plot("count-demo").unwrap()).unwrap();
    let identities = (
        graph.source_document_id.clone(),
        graph.checked_plot_id.clone(),
        graph.expanded_plot_id.clone(),
    );
    let gear = graph.subject_ref(&graph.gears[0].identity).unwrap();
    let mut layout = PatchbayLayout::default();
    layout.move_gear(&graph, &gear, 420, 180).unwrap();
    layout
        .group_gear(&graph, &gear, Some("sensing".into()))
        .unwrap();
    let encoded = serde_json::to_vec(&layout).unwrap();
    let reopened: PatchbayLayout = serde_json::from_slice(&encoded).unwrap();
    reopened.validate().unwrap();
    assert_eq!(reopened.position(&gear.subject_identity), Some((420, 180)));
    assert_eq!(
        identities,
        (
            graph.source_document_id,
            graph.checked_plot_id,
            graph.expanded_plot_id
        )
    );
}

#[test]
fn cord_waypoint_round_trip_is_bounded_face_only() {
    let editor = PlotEditor::from_source(
        PathBuf::from("route.conduit"),
        "plot route {\n    literal: text/literal(\"hello\")\n    upper: text/upper\n    literal.text >> upper.source\n}\n".into(),
    )
    .unwrap();
    let graph = PatchbayGraph::from_expanded(&editor.expand_plot("route").unwrap()).unwrap();
    let identities = (
        graph.source_document_id.clone(),
        graph.checked_plot_id.clone(),
        graph.expanded_plot_id.clone(),
        graph.cords[0].identity.clone(),
    );
    let cord = graph.subject_ref(&graph.cords[0].identity).unwrap();
    let mut layout = PatchbayLayout::default();
    layout.route_cord(&graph, &cord, 420, 240).unwrap();
    let encoded = serde_json::to_vec(&layout).unwrap();
    let reopened: PatchbayLayout = serde_json::from_slice(&encoded).unwrap();
    reopened.validate().unwrap();
    assert_eq!(
        reopened.cord_route(&graph.cords[0].source_port, &graph.cords[0].sink_port),
        Some((420, 240))
    );
    assert_eq!(
        identities,
        (
            graph.source_document_id,
            graph.checked_plot_id,
            graph.expanded_plot_id,
            graph.cords[0].identity.clone()
        )
    );
}

#[test]
fn composite_filter_layout_preserves_source_and_checked_identity() {
    const FILTER: &str = include_str!("../../../../../semantics/audio/dsp/one-pole.conduit");
    let source = format!(
        "{FILTER}\nplot instrument/filter (\n    >> frame: OnePoleFrame...|\n    result: OnePoleOutcome...| >>\n) {{\n    filter: dsp/one-pole()\n    frame >> filter.frame\n    filter.result >> result\n}}\n"
    );
    let mut editor = PlotEditor::from_source_with_catalogs(
        "filter.conduit".into(),
        source.clone(),
        conduit_plot::StartupCatalog::new(),
        conduit_plot::ProfileCatalog::new(),
    )
    .unwrap();
    let graph = editor
        .patchbay_graph_for_authoring("instrument/filter")
        .unwrap();
    let [composition] = graph.compositions.as_slice() else {
        panic!("authored filter composition");
    };
    assert_eq!(composition.back_name, "dsp/one-pole");
    assert_eq!(composition.inputs[0].descriptor.port_id.as_str(), "frame");
    assert_eq!(composition.outputs[0].descriptor.port_id.as_str(), "result");
    assert!(!composition.input_bindings.is_empty());
    assert!(!composition.output_bindings.is_empty());
    let filter = graph
        .gears
        .iter()
        .find(|gear| gear.source_plot == "dsp/one-pole")
        .unwrap();
    let source_cord = graph
        .cords
        .iter()
        .find(|cord| {
            cord.source_origin
                .as_ref()
                .is_some_and(|origin| origin.source_plot == "instrument/filter")
        })
        .unwrap();
    let origin = source_cord.source_origin.as_ref().unwrap();
    let span = origin.source_span;
    assert!(source[span.start..span.end].contains(">>"));
    let inspection = graph.inspect(&source_cord.identity).unwrap();
    assert!(inspection
        .exact_facts
        .contains(&"source Plot instrument/filter".into()));
    assert!(inspection
        .exact_facts
        .contains(&format!("source line {} column {}", span.line, span.column)));
    let reference = graph.subject_ref(&filter.identity).unwrap();
    let mut layout = PatchbayLayout::default();
    layout.move_gear(&graph, &reference, 420, 180).unwrap();
    let restored: PatchbayLayout =
        serde_json::from_slice(&serde_json::to_vec(&layout).unwrap()).unwrap();
    restored.validate().unwrap();
    assert_eq!(restored.position(&filter.identity), Some((420, 180)));
    assert_eq!(
        editor
            .patchbay_graph_for_authoring("instrument/filter")
            .unwrap(),
        graph
    );
    assert_eq!(editor.view().source, source);
    let before_filter = editor
        .expand_plot_for_authoring("dsp/one-pole")
        .unwrap()
        .expanded;
    let subtraction = ".sample - low";
    assert_eq!(source.matches(subtraction).count(), 1);
    let edited = source.replacen(subtraction, ".sample - low - 1", 1);
    editor.replace_source(edited).unwrap();
    editor.recheck().unwrap();
    let revised = editor
        .patchbay_graph_for_authoring("instrument/filter")
        .unwrap();
    assert_eq!(graph.front_inputs, revised.front_inputs);
    assert_eq!(graph.front_outputs, revised.front_outputs);
    assert_ne!(graph.source_document_id, revised.source_document_id);
    assert_eq!(graph.checked_plot_id, revised.checked_plot_id);
    let after_filter = editor
        .expand_plot_for_authoring("dsp/one-pole")
        .unwrap()
        .expanded;
    assert_ne!(before_filter.checked_plot_id, after_filter.checked_plot_id);
    assert_ne!(
        before_filter.gears[0].configuration,
        after_filter.gears[0].configuration
    );
    assert_ne!(graph.expanded_plot_id, revised.expanded_plot_id);
    assert_eq!(
        revised.resolve_subject_ref(&reference),
        Err(patchbay_graph::PatchbayGraphError::StaleGraphBasis)
    );
}
