use crate::*;
use alloc::{string::String, vec};

fn document() -> PatchbayWorkspace {
    serde_json::from_str(include_str!(
        "../../../../proof/browser/fixtures/patchbay-workspace.json"
    ))
    .unwrap()
}

#[test]
fn workspace_shared_browser_native_document_round_trips_without_runtime_truth() {
    let document = document();
    document.validate().unwrap();
    let encoded = serde_json::to_string(&document).unwrap();
    assert!(encoded.len() < MAX_WORKSPACE_BYTES);
    assert_eq!(document, serde_json::from_str(&encoded).unwrap());
    assert_eq!(document.layouts.len(), 2);
    assert_eq!(
        document.layout_for_basis(&document.basis).unwrap().name,
        "Teaching"
    );
    assert!(!encoded.contains("plan_id"));
    let mut changed = document.clone();
    changed.active_layout = "Vertical".into();
    assert_eq!(changed.basis, document.basis);
    assert_ne!(
        changed.layout_for_basis(&changed.basis).unwrap().positions,
        document.layouts[0].positions
    );
}

#[test]
fn workspace_orphans_and_changed_basis_are_explicit_and_retained() {
    let document = document();
    let subjects = vec![String::from("gear/source")];
    let correlation = document.correlate(&document.basis, &subjects).unwrap();
    assert!(correlation.basis_matches);
    assert!(correlation
        .orphaned_subjects
        .contains(&String::from("gear/sink")));
    let mut basis = document.basis.clone();
    basis.checked_plot_id = "checked/renamed".into();
    assert!(!document.correlate(&basis, &subjects).unwrap().basis_matches);
    assert_eq!(
        document.layout_for_basis(&basis),
        Err(WorkspaceError::ChangedBasis)
    );
    assert_eq!(document, self::document());
}

#[test]
fn workspace_refuses_future_unknown_duplicate_and_unbounded_state() {
    let mut value = serde_json::to_value(document()).unwrap();
    value["plan_id"] = "invented/live-truth".into();
    assert!(serde_json::from_value::<PatchbayWorkspace>(value).is_err());
    let mut document = document();
    document.schema = "conduit.patchbay.workspace/v2".into();
    assert_eq!(document.validate(), Err(WorkspaceError::UnsupportedSchema));
    document.schema = PATCHBAY_WORKSPACE_SCHEMA.into();
    document.layouts[0].positions[0].x = 32768;
    assert_eq!(document.validate(), Err(WorkspaceError::InvalidGeometry));
    document.layouts[0].positions[0].x = 0;
    let duplicate = document.layouts[0].positions[0].clone();
    document.layouts[0].positions.push(duplicate);
    assert_eq!(document.validate(), Err(WorkspaceError::DuplicateIdentity));
}

#[test]
fn workspace_routes_have_only_bounded_geometry_and_strict_nested_fields() {
    let mut document = document();
    document.layouts[0].routes[0]
        .points
        .push(WorkspacePoint { x: 1, y: 2 });
    assert_eq!(document.validate(), Err(WorkspaceError::InvalidRoute));
    let mut value = serde_json::to_value(self::document()).unwrap();
    value["layouts"][0]["routes"][0]["host"] = "not-editor-state".into();
    assert!(serde_json::from_value::<PatchbayWorkspace>(value).is_err());
    document = self::document();
    document.layouts[0].notes[0].text = "é".repeat(1025);
    assert_eq!(document.validate(), Err(WorkspaceError::BoundExceeded));
}

#[test]
fn workspace_migration_maps_only_exact_legacy_subjects_and_drops_selection() {
    let legacy: LegacyFlowFace = serde_json::from_str(
        r#"{
        "schema":"conduit.patchbay.flow-face/v1",
        "workspaceIdentity":"exact/workspace",
        "nodes":[{"id":"renderer/wrapper","position":{"x":-1.9,"y":2.8},"selected":true}],
        "viewport":{"x":0,"y":0,"zoom":1}
    }"#,
    )
    .unwrap();
    let basis = document().basis;
    let mapping = vec![("renderer/wrapper".into(), "gear/source".into())];
    let migrated = legacy
        .migrate("exact/workspace", basis.clone(), &mapping)
        .unwrap();
    assert_eq!(
        migrated.layouts[0].positions[0],
        WorkspacePosition {
            subject: "gear/source".into(),
            x: -1,
            y: 2
        }
    );
    assert_eq!(
        migrated,
        legacy
            .migrate("exact/workspace", basis.clone(), &mapping)
            .unwrap()
    );
    assert_eq!(
        legacy.migrate("changed/workspace", basis.clone(), &mapping),
        Err(WorkspaceError::ChangedBasis)
    );
    assert_eq!(
        legacy.migrate("exact/workspace", basis, &[]),
        Err(WorkspaceError::UnmappedLegacySubject)
    );
}

#[test]
fn composite_filter_layout_preserves_source_and_checked_identity() {
    const FILTER: &str = include_str!("../../../../semantics/audio/dsp/one-pole.conduit");
    let source = alloc::format!(
        "{FILTER}\nplot instrument/filter (\n    >> frame: OnePoleFrame...|\n    result: OnePoleOutcome...| >>\n) {{\n    filter: dsp/one-pole()\n    frame >> filter.frame\n    filter.result >> result\n}}\n"
    );
    let startup = conduit_plot::StartupCatalog::new();
    let profiles = conduit_plot::ProfileCatalog::new();
    let expand = |source, plot| {
        let checked = conduit_plot::check_syntax_document(
            &conduit_plot::parse_syntax_document(source),
            &startup,
        )
        .unwrap();
        conduit_plot::expand_canonical_plot_for_authoring(&checked, plot, &profiles).unwrap()
    };

    let expanded = expand(&source, "instrument/filter");
    let graph = PatchbayGraph::from_authoring(&expanded).unwrap();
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
    assert!(inspection.exact_facts.contains(&alloc::format!(
        "source line {} column {}",
        span.line,
        span.column
    )));
    let reference = graph.subject_ref(&filter.identity).unwrap();
    let mut layout = PatchbayLayout::default();
    layout.move_gear(&graph, &reference, 420, 180).unwrap();
    let restored: PatchbayLayout =
        serde_json::from_slice(&serde_json::to_vec(&layout).unwrap()).unwrap();
    restored.validate().unwrap();
    assert_eq!(restored.position(&filter.identity), Some((420, 180)));
    assert_eq!(
        PatchbayGraph::from_authoring(&expand(&source, "instrument/filter")).unwrap(),
        graph
    );

    let edited = source.replace(
        "let difference = .sample - low",
        "let difference = .sample - low - 1",
    );
    let changed = expand(&edited, "instrument/filter");
    let revised = PatchbayGraph::from_authoring(&changed).unwrap();
    assert_eq!(graph.front_inputs, revised.front_inputs);
    assert_eq!(graph.front_outputs, revised.front_outputs);
    assert_ne!(graph.source_document_id, revised.source_document_id);
    assert_eq!(graph.checked_plot_id, revised.checked_plot_id);
    let before_filter = expand(&source, "dsp/one-pole");
    let after_filter = expand(&edited, "dsp/one-pole");
    assert_ne!(
        before_filter.expanded.checked_plot_id,
        after_filter.expanded.checked_plot_id
    );
    assert_ne!(
        before_filter.expanded.gears[0].configuration,
        after_filter.expanded.gears[0].configuration
    );
    assert_ne!(graph.expanded_plot_id, revised.expanded_plot_id);
    assert_eq!(
        revised.resolve_subject_ref(&reference),
        Err(PatchbayGraphError::StaleGraphBasis)
    );
}
