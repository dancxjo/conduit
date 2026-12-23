use conduit_core::{ConfigurationValue, Quantity, Unit};

use crate::{FaceControlKind, PatchbayGraph, PlotEditor, PlotEditorError};

fn editor(source: &str) -> PlotEditor {
    PlotEditor::from_source("front-controls.conduit".into(), source.into()).unwrap()
}

#[test]
fn front_controls_project_actual_values_and_visible_contracts() {
    let editor = editor("plot controls {\n    clock: time/every(freq = 25ms)\n}\n");
    let graph = PatchbayGraph::from_expanded(&editor.expand_plot("controls").unwrap()).unwrap();
    let controls = &graph.gears[0].controls;
    assert_eq!(controls.len(), 1);
    assert_eq!(
        controls[0].value,
        ConfigurationValue::Quantity(
            conduit_core::QuantityConfigurationValue::from_value(Quantity::new(
                25,
                Unit::Millisecond
            ))
            .unwrap()
        )
    );
    assert!(matches!(
        controls[0].kind,
        FaceControlKind::Number {
            unit: Some(ref unit),
            ..
        } if unit == "ms"
    ));
}

#[test]
fn timing_controls_expose_bounded_duration_policy_and_capacity() {
    let editor = editor(
        "plot controls {\n    stable: time/debounce(duration-ms = 25ms, policy = \"trailing\", maximum-values = 4)\n}\n",
    );
    let graph = PatchbayGraph::from_expanded(&editor.expand_plot("controls").unwrap()).unwrap();
    let controls = &graph.gears[0].controls;
    assert_eq!(controls.len(), 3);
    assert!(matches!(
        controls[0].kind,
        FaceControlKind::Number {
            minimum: 0,
            maximum: conduit_semantic_catalog::TIME_MAXIMUM_DURATION_MS,
            unit: Some(ref unit)
        } if unit == "ms"
    ));
    assert!(matches!(
        controls[1].kind,
        FaceControlKind::TextChoice { ref choices }
            if choices == &[conduit_semantic_catalog::TIME_POLICY_TRAILING.to_string()]
    ));
    assert!(matches!(
        controls[2].kind,
        FaceControlKind::Range {
            minimum: 1,
            maximum: conduit_semantic_catalog::TIME_MAXIMUM_VALUES,
            unit: None
        }
    ));
}

#[test]
fn input_semantic_controls_project_authoritative_finite_defaults() {
    let mut editor =
        editor("plot input_controls {\n    keymap: input/keymap\n    chords: input/chords\n}\n");
    let graph =
        PatchbayGraph::from_expanded(&editor.expand_plot("input_controls").unwrap()).unwrap();
    let keymap = graph
        .gears
        .iter()
        .find(|gear| gear.gear_id.as_str().ends_with("keymap"))
        .unwrap();
    assert_eq!(
        keymap.controls[0].value,
        ConfigurationValue::Structured(conduit_human::default_keymap_configuration())
    );
    assert!(matches!(
        keymap.controls[0].kind,
        FaceControlKind::StructuredSource
    ));
    assert!(keymap.controls[0].interaction.is_none());
    let chords = graph
        .gears
        .iter()
        .find(|gear| gear.gear_id.as_str().ends_with("chords"))
        .unwrap();
    assert_eq!(
        chords.controls[0].value,
        ConfigurationValue::Text(conduit_human::CORE_CHORD_MAP.into())
    );
    let source = editor.view().source;
    assert!(matches!(
        editor.set_gear_configuration(
            0,
            &graph.expanded_plot_id,
            "keymap",
            "layout",
            ConfigurationValue::Structured(conduit_human::default_keymap_configuration()),
        ),
        Err(PlotEditorError::InvalidConfiguration(message))
            if message.contains("common interaction contract")
    ));
    assert_eq!(editor.view().source, source);
}

#[test]
fn instrument_synth_exposes_every_control_and_an_edit_requires_a_new_plan() {
    let mut editor = editor(
        "plot instrument {\n    synth: music/synth(maximum-voices = 8, oscillator = \"saw\")\n}\n",
    );
    let before = editor.expand_plot("instrument").unwrap();
    let graph = PatchbayGraph::from_expanded(&before).unwrap();
    let synth = &graph.gears[0];
    assert_eq!(synth.controls.len(), 14);
    assert!(synth
        .controls
        .iter()
        .all(|control| control.interaction.is_some()));
    for required in [
        conduit_semantic_catalog::SYNTH_MAXIMUM_VOICES_KEY,
        conduit_semantic_catalog::SYNTH_OSCILLATOR_KEY,
        conduit_semantic_catalog::SYNTH_ATTACK_KEY,
        conduit_semantic_catalog::SYNTH_RELEASE_KEY,
        conduit_semantic_catalog::SYNTH_FILTER_CUTOFF_KEY,
        conduit_semantic_catalog::SYNTH_FILTER_RESONANCE_KEY,
        conduit_semantic_catalog::SYNTH_FILTER_ENVELOPE_KEY,
        conduit_semantic_catalog::SYNTH_LFO_RATE_KEY,
        conduit_semantic_catalog::SYNTH_LFO_DEPTH_KEY,
        conduit_semantic_catalog::SYNTH_MASTER_GAIN_KEY,
    ] {
        assert!(synth.controls.iter().any(|control| control.key == required));
    }
    let host = conduit_std_host::StdHost::new();
    let plan_before = host.plan_expanded_local(&before).unwrap();
    editor
        .set_gear_configuration(
            editor.view().revision,
            &before.expanded_plot_id,
            "synth",
            conduit_semantic_catalog::SYNTH_FILTER_CUTOFF_KEY,
            ConfigurationValue::U64(18_001),
        )
        .unwrap();
    let after = editor.expand_plot("instrument").unwrap();
    let plan_after = host.plan_expanded_local(&after).unwrap();
    assert_ne!(before.checked_plot_id, after.checked_plot_id);
    assert_ne!(before.expanded_plot_id, after.expanded_plot_id);
    assert_ne!(plan_before.plan_id, plan_after.plan_id);
    assert_eq!(
        plan_before.fragments[0].placements[0].configuration[7].value,
        ConfigurationValue::U64(18_000)
    );
    assert_eq!(
        plan_after.fragments[0].placements[0].configuration[7].value,
        ConfigurationValue::U64(18_001)
    );
}

#[test]
fn instrument_configuration_uses_common_typed_proposals_and_replans() {
    use conduit_core::KindId;
    use conduit_human::{HumanInteractionProposal, InteractionProposalPayload, InteractionValue};

    let mut editor = editor(
        "plot instrument {\n    synth: music/synth(maximum-voices = 8, oscillator = \"saw\")\n}\n",
    );
    let before = editor.expand_plot("instrument").unwrap();
    let plan_before = conduit_std_host::StdHost::new()
        .plan_expanded_local(&before)
        .unwrap();
    let graph = PatchbayGraph::from_expanded(&before).unwrap();
    let waveform = graph.gears[0]
        .controls
        .iter()
        .find(|control| control.key == conduit_semantic_catalog::SYNTH_OSCILLATOR_KEY)
        .unwrap();
    let interaction = waveform.interaction.as_ref().unwrap();
    assert!(matches!(
        interaction.contract.family,
        conduit_human::InteractionFamily::ChooseOne(_)
    ));
    let proposal = HumanInteractionProposal::new(
        &interaction.contract,
        &interaction.state,
        1,
        InteractionProposalPayload::selected(vec![InteractionValue::new(
            KindId::from("configuration/text-choice@1"),
            b"triangle".to_vec(),
        )
        .unwrap()])
        .unwrap(),
    )
    .unwrap();
    editor
        .apply_gear_configuration_proposal(
            0,
            &before.expanded_plot_id,
            "synth",
            conduit_semantic_catalog::SYNTH_OSCILLATOR_KEY,
            &proposal,
        )
        .unwrap();
    let after = editor.expand_plot("instrument").unwrap();
    let plan_after = conduit_std_host::StdHost::new()
        .plan_expanded_local(&after)
        .unwrap();
    assert_ne!(before.checked_plot_id, after.checked_plot_id);
    assert_ne!(before.expanded_plot_id, after.expanded_plot_id);
    assert_ne!(plan_before.plan_id, plan_after.plan_id);
    assert!(editor.view().source.contains("oscillator = \"triangle\""));

    let refusal = editor
        .apply_gear_configuration_proposal(
            0,
            &before.expanded_plot_id,
            "synth",
            conduit_semantic_catalog::SYNTH_OSCILLATOR_KEY,
            &proposal,
        )
        .unwrap_err();
    assert!(matches!(refusal, PlotEditorError::StaleRevision { .. }));
}

#[test]
fn signed_scalar_control_is_visible_bounded_and_authored_exactly() {
    let mut editor =
        editor("plot controls {\n    clamp: math/clamp(minimum = -7, maximum = 9)\n}\n");
    let before = editor.expand_plot("controls").unwrap();
    let graph = PatchbayGraph::from_expanded(&before).unwrap();
    assert!(matches!(
        graph.gears[0].controls[0].kind,
        FaceControlKind::ScalarNumber {
            minimum: i64::MIN,
            maximum: i64::MAX,
            unit: "µ"
        }
    ));
    editor
        .set_gear_configuration(
            0,
            &before.expanded_plot_id,
            "clamp",
            "minimum",
            ConfigurationValue::I64(-8),
        )
        .unwrap();
    assert!(editor.view().source.contains("minimum = -8"));
}

#[test]
fn boolean_contract_projects_a_toggle_with_explicit_choices() {
    let gear = conduit_plot::checked_gear_from_parts! {
        semantic_contract: Default::default(),
        gear_id: conduit_core::GearId::from("controls/pulse"),
        kind_id: conduit_core::kind_id(conduit_semantic_catalog::STATE_TOGGLE_KIND),
        kind_contract_revision: conduit_core::KindIdentity::from(
            conduit_semantic_catalog::STATE_TOGGLE_CONTRACT_REVISION,
        ),
        startup_parameters: Vec::new(),
        shorthand: None,
        inputs: Vec::new(),
        outputs: Vec::new(),
        terminal_transductions: Vec::new(),
        resource_ports: Vec::new(),
        configuration: vec![conduit_core::ConfigurationEntry {
            key: "initial".into(),
            value: ConfigurationValue::Bool(true),
        }],
        pool_references: Vec::new(),
    };
    let controls = patchbay_graph::project_front_controls(&gear).unwrap();
    assert!(matches!(
        controls[0].kind,
        FaceControlKind::BooleanChoice {
            choices: ["false", "true"]
        }
    ));
    assert_eq!(controls[0].value, ConfigurationValue::Bool(true));
}

#[test]
fn front_edit_preserves_gear_identity_and_reseals_all_plot_identities() {
    let mut editor = editor("plot controls {\n    clock: time/every(freq = 25ms)\n}\n");
    let before = editor.expand_plot("controls").unwrap();
    let revision = editor.view().revision;
    editor
        .set_gear_configuration(
            revision,
            &before.expanded_plot_id,
            "clock",
            "freq",
            ConfigurationValue::Quantity(
                conduit_core::QuantityConfigurationValue::from_value(Quantity::new(
                    26,
                    Unit::Millisecond,
                ))
                .unwrap(),
            ),
        )
        .unwrap();
    let after = editor.expand_plot("controls").unwrap();
    assert_eq!(before.gears[0].gear_id, after.gears[0].gear_id);
    assert_ne!(before.source_document_id, after.source_document_id);
    assert_ne!(before.checked_plot_id, after.checked_plot_id);
    assert_ne!(before.expanded_plot_id, after.expanded_plot_id);
    assert!(editor.view().source.contains("freq = 26ms"));
}

#[test]
fn front_edit_accepts_an_open_back_with_runtime_front_ports() {
    let mut editor = editor(
        "plot greet (\n    name: Text >> text: Text\n) {\n    join: text/join(\"Hello\")\n    name >> join >> text\n}\n\nplot welcome {\n    hello: greet\n    \"Travis\" >> hello >> face/text(\"Message\")\n}\n",
    );
    editor.open_back("greet").unwrap();
    let before = editor.expand_plot_for_authoring("greet").unwrap();
    editor
        .set_gear_configuration(
            editor.view().revision,
            &before.expanded.expanded_plot_id,
            "join",
            "prefix",
            ConfigurationValue::Text("Howdy".into()),
        )
        .unwrap();
    assert!(editor.view().source.contains("text/join(\"Howdy\")"));
    assert_eq!(editor.view().open_plot, "greet");
}

#[test]
fn default_value_becomes_an_authored_named_argument() {
    let mut editor = editor("plot controls {\n    stable: time/debounce\n}\n");
    let before = editor.expand_plot("controls").unwrap();
    editor
        .set_gear_configuration(
            0,
            &before.expanded_plot_id,
            "stable",
            "duration-ms",
            ConfigurationValue::Quantity(
                conduit_core::QuantityConfigurationValue::from_value(conduit_core::Quantity::new(
                    3,
                    conduit_core::Unit::Millisecond,
                ))
                .unwrap(),
            ),
        )
        .unwrap();
    assert!(editor
        .view()
        .source
        .contains("stable: time/debounce(duration-ms = 3ms)"));
}

#[test]
fn invalid_and_stale_edits_are_immediate_atomic_refusals() {
    let mut editor = editor("plot controls {\n    stable: time/debounce(maximum-values = 3)\n}\n");
    let before = editor.expand_plot("controls").unwrap();
    let source = editor.view().source;
    let error = editor
        .set_gear_configuration(
            0,
            &before.expanded_plot_id,
            "stable",
            "maximum-values",
            ConfigurationValue::U64(conduit_semantic_catalog::TIME_MAXIMUM_VALUES + 1),
        )
        .unwrap_err();
    assert!(
        matches!(error, PlotEditorError::InvalidConfiguration(ref message) if message.contains("CND-FRM-040")),
        "{error:?}"
    );
    assert_eq!(editor.view().source, source);
    let error = editor
        .set_gear_configuration(
            1,
            &before.expanded_plot_id,
            "stable",
            "maximum-values",
            ConfigurationValue::U64(8),
        )
        .unwrap_err();
    assert!(matches!(error, PlotEditorError::StaleRevision { .. }));
    assert_eq!(editor.view().source, source);
}

#[test]
fn bounded_text_control_escapes_canonical_source() {
    let mut editor = editor("plot controls {\n    literal: text/literal(\"hello\")\n}\n");
    let before = editor.expand_plot("controls").unwrap();
    editor
        .set_gear_configuration(
            0,
            &before.expanded_plot_id,
            "literal",
            "value",
            ConfigurationValue::Text("say \\\"hi\\\"".into()),
        )
        .unwrap();
    assert!(editor.view().source.contains("\"say \\\\\\\"hi\\\\\\\"\""));
    assert_eq!(
        editor.expand_plot("controls").unwrap().gears[0].configuration[0].value,
        ConfigurationValue::Text("say \\\"hi\\\"".into())
    );
}

#[test]
fn finite_text_contract_projects_an_exact_choice_and_rejects_invented_values() {
    let mut editor = editor("plot controls {\n    compare: logic/compare(operator = \"eq\")\n}\n");
    let before = editor.expand_plot("controls").unwrap();
    let control = &PatchbayGraph::from_expanded(&before).unwrap().gears[0].controls[0];
    assert!(matches!(
        &control.kind,
        FaceControlKind::TextChoice { choices }
            if choices == &["lt", "le", "eq", "ne", "ge", "gt"]
    ));
    let source = editor.view().source;
    assert!(matches!(
        editor.set_gear_configuration(
            0,
            &before.expanded_plot_id,
            "compare",
            "operator",
            ConfigurationValue::Text("contains".into()),
        ),
        Err(PlotEditorError::InvalidConfiguration(message)) if message.contains("CND-FRM-040")
    ));
    assert_eq!(editor.view().source, source);
}

#[test]
fn physical_unit_control_keeps_typed_source_when_edited() {
    let mut editor = editor("plot controls {\n    map: math/map-quantity(unit = Hz)\n}\n");
    let before = editor.expand_plot("controls").unwrap();
    let graph = PatchbayGraph::from_expanded(&before).unwrap();
    let control = graph.gears[0]
        .controls
        .iter()
        .find(|control| control.key == "unit")
        .unwrap();
    assert!(matches!(
        control.kind,
        FaceControlKind::PhysicalSource { .. }
    ));
    assert!(matches!(control.value, ConfigurationValue::Unit(_)));
    editor
        .set_gear_configuration(
            0,
            &before.expanded_plot_id,
            "map",
            "unit",
            ConfigurationValue::Unit(conduit_core::UnitConfigurationValue::parse("kHz").unwrap()),
        )
        .unwrap();
    assert!(editor.view().source.contains("unit = kHz"));
    let after = editor.expand_plot("controls").unwrap();
    let graph = PatchbayGraph::from_expanded(&after).unwrap();
    let control = graph.gears[0]
        .controls
        .iter()
        .find(|control| control.key == "unit")
        .unwrap();
    assert!(
        matches!(&control.value, ConfigurationValue::Unit(value) if value.value() == conduit_core::Unit::resolve("kHz").unwrap())
    );
}

#[test]
fn scalar_amplitude_edit_rechecks_the_active_authoring_profile() {
    let mut editor = editor("plot controls {\n    level: scalar/literal(value = 0)\n}\n");
    let before = editor
        .expand_plot_for_authoring("controls")
        .unwrap()
        .expanded;
    editor
        .set_gear_configuration(
            0,
            &before.expanded_plot_id,
            "level",
            "value",
            ConfigurationValue::I64(500_000),
        )
        .unwrap();
    assert!(editor
        .view()
        .source
        .contains("scalar/literal(value = 500000)"));
    let after = editor
        .expand_plot_for_authoring("controls")
        .unwrap()
        .expanded;
    assert_ne!(before.expanded_plot_id, after.expanded_plot_id);
    assert_eq!(
        editor.set_gear_configuration(
            1,
            &before.expanded_plot_id,
            "level",
            "value",
            ConfigurationValue::I64(0)
        ),
        Err(PlotEditorError::StaleGraphBasis)
    );
}
