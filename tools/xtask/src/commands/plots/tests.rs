use super::*;
use std::collections::BTreeSet;

fn inventory_plot() -> InventoryPlot {
    InventoryPlot {
        slug: "fixture".into(),
        title: "Fixture".into(),
        entry: "composition".into(),
        reusable_entries: Vec::new(),
        initial_body_order: None,
        initial_body_face_profile: 0,
        workspace_catalog: true,
        previous_source: None,
        deterministic: None,
        deterministic_not_applicable: None,
        browser_safe: None,
        browser_safe_not_applicable: None,
        graceful_fallback: None,
    }
}

#[test]
fn quiet_check_suppresses_human_output_without_hiding_json() {
    assert_eq!(
        check_output_mode(&GlobalOpts {
            quiet: true,
            ..GlobalOpts::default()
        }),
        None
    );
    assert_eq!(
        check_output_mode(&GlobalOpts {
            quiet: true,
            json: true,
            ..GlobalOpts::default()
        }),
        Some(true)
    );
    assert_eq!(check_output_mode(&GlobalOpts::default()), Some(false));
}

#[test]
fn explicit_inventory_covers_canonical_sources_and_checks_every_entry() {
    let root = crate::workspace::workspace_root().unwrap();
    let inventory = load_inventory(&root).unwrap();
    let tutorial = inventory
        .plots
        .iter()
        .find(|plot| plot.slug == "tour")
        .expect("resident Tutorial remains explicitly inventoried");
    assert!(tutorial.workspace_catalog);
    assert_eq!(tutorial.initial_body_order, Some(14));
    let report = build_report(&root, false, &GlobalOpts::default()).unwrap();
    let checks: Vec<_> = report
        .results
        .iter()
        .filter(|result| result.proof_mode == "check")
        .collect();
    assert_eq!(checks.len(), inventory.plots.len());
    assert!(
        checks.iter().all(|result| result.status == "passed"),
        "reviewed plot checks failed: {:?}",
        checks
            .iter()
            .filter(|result| result.status != "passed")
            .map(|result| (&result.slug, &result.plot_entry, &result.reason))
            .collect::<Vec<_>>()
    );
    let little_seismograph = checks
        .iter()
        .find(|result| result.slug == "little-seismograph")
        .expect("Little Seismograph is explicitly reviewed");
    assert_eq!(little_seismograph.title, "Little Seismograph");
    assert_eq!(little_seismograph.plot_entry, "little-seismograph-display");
    assert_eq!(
        little_seismograph.source_path,
        "plots/little-seismograph/main.conduit"
    );
    assert!(little_seismograph.source_document_id.is_some());
    assert!(little_seismograph.checked_plot_id.is_some());
    let normalized_control_measurement = checks
        .iter()
        .find(|result| result.slug == "normalized-control-measurement")
        .expect("Normalized Control Measurement is explicitly reviewed");
    assert_eq!(
        normalized_control_measurement.plot_entry,
        "normalized-control-measurement"
    );
    assert_eq!(
        normalized_control_measurement.source_path,
        "plots/normalized-control-measurement/main.conduit"
    );
    assert!(normalized_control_measurement.source_document_id.is_some());
    assert!(normalized_control_measurement.checked_plot_id.is_some());
    let button = checks
        .iter()
        .find(|result| result.slug == "button-across-room")
        .expect("reviewed Button Across the Room result");
    assert_eq!(button.title, "Button Across the Room");
    assert_eq!(button.source_path, "plots/button-across-room/main.conduit");
    assert_eq!(button.plot_entry, "button_across_room");
    assert!(button.source_document_id.is_some());
    assert!(button.checked_plot_id.is_some());
    assert!(report
        .results
        .iter()
        .all(|result| result.status != "skipped"));
    let reusable: Vec<_> = report
        .results
        .iter()
        .filter(|result| result.proof_mode == "reusable-check")
        .collect();
    let declared_reusable: Vec<_> = inventory
        .plots
        .iter()
        .flat_map(|plot| &plot.reusable_entries)
        .collect();
    assert_eq!(reusable.len(), declared_reusable.len());
    assert!(reusable.iter().all(|result| {
        result.status == "passed"
            && result.source_document_id.is_some()
            && result.checked_plot_id.is_some()
    }));
    assert_eq!(
        reusable
            .iter()
            .map(|result| (&result.source_path, &result.plot_entry))
            .collect::<BTreeSet<_>>()
            .len(),
        reusable.len()
    );
    let composition: Vec<_> = report
        .results
        .iter()
        .filter(|result| result.proof_mode == "composition-check")
        .collect();
    assert_eq!(composition.len(), declared_reusable.len());
    assert_eq!(
        composition
            .iter()
            .filter(|result| result.status == "passed")
            .count(),
        declared_reusable
            .iter()
            .filter(|entry| entry.composition.is_some())
            .count()
    );
    assert_eq!(
        composition
            .iter()
            .filter(|result| result.status == "unavailable")
            .count(),
        declared_reusable
            .iter()
            .filter(|entry| entry.composition.is_none())
            .count()
    );
    assert!(composition
        .iter()
        .all(|result| { result.source_document_id.is_some() && result.checked_plot_id.is_some() }));
    assert!(composition
        .iter()
        .filter(|result| result.status == "passed")
        .all(|result| result.composition_root_checked_plot_id.is_some()
            && result.composition_root_entry.is_some()
            && !result.gear_occurrences.is_empty()));
    let reusable_deterministic: Vec<_> = report
        .results
        .iter()
        .filter(|result| result.proof_mode == "reusable-deterministic")
        .collect();
    assert_eq!(reusable_deterministic.len(), declared_reusable.len());
    assert!(reusable_deterministic
        .iter()
        .all(|result| result.status == "unavailable"));
}

#[test]
fn composition_check_refuses_an_inexact_occurrence_declaration() {
    let root = crate::workspace::workspace_root().unwrap();
    let mut inventory = load_inventory(&root).unwrap();
    let plot = inventory
        .plots
        .iter_mut()
        .find(|plot| plot.slug == "count")
        .unwrap();
    plot.reusable_entries[0]
        .composition
        .as_mut()
        .unwrap()
        .occurrences = vec!["invented".into()];
    let results = composition::check_all(
        &root,
        plot,
        "plots/count/main.conduit",
        &catalogs().unwrap(),
    );
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].status, "failed");
    assert!(results[0].reason.contains("expected {\"invented\"}"));
}

#[test]
fn standard_catalog_checks_the_current_house_model_contract() {
    let root = crate::workspace::workspace_root().unwrap();
    let source = fs::read_to_string(root.join("plots/house-conversation/main.conduit")).unwrap();
    let (startup, _) = catalogs().unwrap();
    conduit_plot::check_syntax_document(&conduit_plot::parse_syntax_document(&source), &startup)
        .unwrap();
}

#[test]
fn initial_body_bundle_is_selected_by_the_shared_inventory() {
    let root = crate::workspace::workspace_root().unwrap();
    let output = std::env::temp_dir().join(format!(
        "conduit-initial-plots-{}.conduit",
        std::process::id()
    ));
    bundle_initial_body(&root, &output).unwrap();
    let source = fs::read_to_string(&output).unwrap();
    let _ = fs::remove_file(output);
    assert!(source.contains("plot morse_network"));
    assert!(source.contains("plot memory_lantern"));
    assert!(source.contains("plot desk_telegraph"));
    let bundle: serde_json::Value = serde_json::from_str(&source).unwrap();
    assert_eq!(bundle["schema"], "conduit.creche/reviewed-plot-bundle@2");
    let plots = bundle["plots"].as_array().unwrap();
    let expected = [
        ("morse-network", "morse_network"),
        ("memory-lantern", "memory_lantern"),
        ("desk-telegraph", "desk_telegraph"),
        ("button-across-room", "button_across_room"),
        ("clock", "clock-demo"),
        ("startup-chime", "startup_chime"),
        ("first-wake-chime", "first_wake_chime"),
        ("firefly-choir", "firefly-choir"),
        ("night-radio", "night-radio"),
        ("secret-knock", "secret-knock-demo"),
        ("pocket-theremin", "phone-two-axis-controller"),
        ("patchbay", "patchbay"),
        ("little-seismograph", "little-seismograph-display"),
        ("tour", "tour"),
        (
            "resident-ambient-clock-weather",
            "resident-ambient-clock-weather",
        ),
        ("stem", "stem/main"),
        ("resident-ambient-wallpaper", "resident-ambient-wallpaper"),
        ("ambient-home", "ambient-resident"),
    ];
    assert_eq!(plots.len(), expected.len());
    for (plot, (slug, entry)) in plots.iter().zip(expected) {
        assert_eq!(plot["slug"], slug);
        assert_eq!(plot["entry"], entry);
        assert_eq!(
            plot["source"].as_str().unwrap(),
            fs::read_to_string(root.join(format!("plots/{slug}/main.conduit"))).unwrap(),
            "the bundled source for {slug} must retain its canonical bytes"
        );
    }
}

#[test]
fn reusable_entries_refuse_empty_duplicate_and_root_identities() {
    let mut plot = inventory_plot();
    plot.reusable_entries.push(ReusablePlot {
        entry: "helper".into(),
        title: "Helper".into(),
        composition: Some(CompositionOracle {
            parent: "composition".into(),
            occurrences: vec!["use".into()],
        }),
        deterministic: None,
    });
    assert!(inventory::reusable_entries_are_valid(&plot));

    plot.reusable_entries.push(ReusablePlot {
        entry: "helper".into(),
        title: "Duplicate".into(),
        composition: None,
        deterministic: None,
    });
    assert!(!inventory::reusable_entries_are_valid(&plot));
    plot.reusable_entries[1].entry = "composition".into();
    assert!(!inventory::reusable_entries_are_valid(&plot));
    plot.reusable_entries[1].entry = "another".into();
    plot.reusable_entries[1].title.clear();
    assert!(!inventory::reusable_entries_are_valid(&plot));
    plot.reusable_entries.truncate(1);
    plot.reusable_entries[0]
        .composition
        .as_mut()
        .unwrap()
        .occurrences = vec!["use".into(), "use".into()];
    assert!(!inventory::reusable_entries_are_valid(&plot));
}

#[test]
fn one_source_failure_does_not_prevent_later_inventory_results() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "conduit-plot-failure-isolation-{}-{unique}",
        std::process::id()
    ));
    fs::create_dir_all(root.join("plots/bad")).unwrap();
    fs::create_dir_all(root.join("plots/good")).unwrap();
    fs::write(
        root.join("plots/inventory.toml"),
        r#"schema = "conduit.reviewed-plot-inventory/v2"
maximum_plots = 2
maximum_combined_workloads = 1

[[plots]]
slug = "bad"
title = "Bad"
entry = "bad"

[[plots]]
slug = "good"
title = "Good"
entry = "good"
deterministic_not_applicable = "checking-only fixture"
browser_safe_not_applicable = "checking-only fixture"

[[combined_workloads]]
slug = "fixture-workload"
title = "Fixture Workload"
workload_revision = 0
entries = [
  { slug = "bad", entry = "bad" },
  { slug = "good", entry = "good" },
]
deterministic = { package = "fixture", test = "fixture", case = "fixture", plan_play_evidence = true, workload_revision_evidence = true }
"#,
    )
    .unwrap();
    fs::write(root.join("plots/bad/main.conduit"), "plot bad {\n").unwrap();
    fs::write(root.join("plots/good/main.conduit"), "plot good {\n}\n").unwrap();

    let report = build_report(&root, false, &GlobalOpts::default()).unwrap();
    fs::remove_dir_all(&root).unwrap();
    assert!(report.results.iter().any(|result| {
        result.slug == "bad" && result.proof_mode == "check" && result.status == "failed"
    }));
    assert!(report.results.iter().any(|result| {
        result.slug == "good" && result.proof_mode == "check" && result.status == "passed"
    }));
    assert!(report.results.iter().any(|result| {
        result.slug == "good"
            && result.proof_mode == "deterministic"
            && result.status == "not_applicable"
    }));
}

#[test]
fn combined_workload_is_projected_without_static_execution_claims() {
    let root = crate::workspace::workspace_root().unwrap();
    let report = build_report(&root, false, &GlobalOpts::default()).unwrap();
    let combined = report
        .results
        .iter()
        .filter(|result| result.proof_mode == "combined-deterministic")
        .collect::<Vec<_>>();
    assert_eq!(combined.len(), 3);
    assert_eq!(
        combined
            .iter()
            .map(|result| result.slug.as_str())
            .collect::<BTreeSet<_>>(),
        BTreeSet::from(["desk-telegraph", "memory-lantern", "morse-network"])
    );
    assert!(combined.iter().all(|result| {
        result.status == "unavailable"
            && result.workload_slug.as_deref() == Some("initial-three-plot-body")
            && result.workload_title.as_deref() == Some("Initial Three-Plot Body")
            && result.duration_millis == 0
            && result.workload_revision.is_none()
            && result.plan_id.is_none()
            && result.play_id.is_none()
            && result.source_document_id.is_some()
            && result.checked_plot_id.is_some()
    }));
}

#[test]
fn selected_plot_report_excludes_unrelated_and_combined_workloads() {
    let root = crate::workspace::workspace_root().unwrap();
    let report = build_selected_report(
        &root,
        false,
        &GlobalOpts::default(),
        Some("physical-values"),
    )
    .unwrap();
    assert_eq!(report.results.len(), 2);
    assert!(report
        .results
        .iter()
        .all(|result| result.slug == "physical-values"));
    assert_eq!(report.results[0].status, "passed");
    assert!(build_selected_report(
        &root,
        false,
        &GlobalOpts::default(),
        Some("missing-reviewed-plot")
    )
    .is_err());
}

#[test]
fn selected_plot_cli_refuses_browser_mode() {
    use clap::Parser;
    #[derive(Parser)]
    struct Entrance {
        #[command(flatten)]
        args: PlotsArgs,
    }
    assert!(Entrance::try_parse_from([
        "plots",
        "run",
        "--deterministic",
        "--plot",
        "physical-values"
    ])
    .is_ok());
    assert!(
        Entrance::try_parse_from(["plots", "run", "--browser", "--plot", "physical-values"])
            .is_err()
    );
}

#[test]
fn workspace_catalog_preserves_memory_lantern_semantic_editor_requirement() {
    let root = crate::workspace::workspace_root().unwrap();
    let output = std::env::temp_dir().join(format!(
        "conduit-editor-workspace-catalog-{}.json",
        std::process::id()
    ));
    bundle_workspace_catalog(&root, &output).unwrap();
    let bytes = fs::read(&output).unwrap();
    fs::remove_file(&output).unwrap();
    assert!(bytes.len() <= WORKSPACE_CATALOG_BYTES);
    let catalog: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    // Compact only the shared fallback; retain every authored availability
    // explanation and the exact existing nonempty string wire contract.
    let inventory = load_inventory(&root).unwrap();
    for entry in inventory.plots.iter().filter(|plot| plot.workspace_catalog) {
        let plot = catalog["plots"]
            .as_array()
            .unwrap()
            .iter()
            .find(|plot| plot["slug"].as_str() == Some(entry.slug.as_str()))
            .unwrap();
        assert_eq!(
            plot["unavailable_hint"].as_str(),
            Some(
                entry
                    .browser_safe_not_applicable
                    .as_deref()
                    .unwrap_or("No current admitted Host/Base realization.")
            ),
            "{}",
            entry.slug
        );
    }
    assert_eq!(
        catalog["maximum_plots"],
        conduit_plot_library::MAX_LIBRARY_PLOTS
    );
    assert!(catalog["plots"]
        .as_array()
        .unwrap()
        .iter()
        .all(|plot| plot["slug"] != "quantity-projection"));
    let home = catalog["plots"]
        .as_array()
        .unwrap()
        .iter()
        .find(|plot| plot["slug"] == "ambient-home")
        .unwrap();
    assert_eq!(home["entry"], "ambient-resident");
    assert_eq!(
        home["source"],
        fs::read_to_string(root.join("plots/ambient-home/main.conduit")).unwrap()
    );
    assert_eq!(
        home["required_kinds"],
        serde_json::json!([
            conduit_semantic_catalog::AMBIENT_HOME_OBSERVE_KIND,
            conduit_semantic_catalog::AMBIENT_HOME_FACE_KIND,
            "time/every"
        ])
    );
    let memory = catalog["plots"]
        .as_array()
        .unwrap()
        .iter()
        .find(|plot| plot["slug"] == "memory-lantern")
        .unwrap();
    assert_eq!(
        memory["required_kinds"],
        serde_json::json!([
            conduit_semantic_catalog::FACE_EDIT_DOCUMENT_KIND,
            "state/latest"
        ])
    );
    assert_eq!(
        memory["source"],
        fs::read_to_string(root.join("plots/memory-lantern/main.conduit")).unwrap()
    );
    let patchbay = catalog["plots"]
        .as_array()
        .unwrap()
        .iter()
        .find(|plot| plot["slug"] == "patchbay")
        .unwrap();
    assert_eq!(
        patchbay["required_kinds"],
        serde_json::json!(["patchbay/accept-interaction"])
    );
    assert_eq!(
        patchbay["source"],
        fs::read_to_string(root.join("plots/patchbay/main.conduit")).unwrap()
    );
}
