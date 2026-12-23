use crate::{PlotEditor, PlotEditorError};
use conduit_core::{kind_id, ConfigurationValue};
use std::path::PathBuf;

fn editor() -> PlotEditor {
    PlotEditor::from_source(PathBuf::from("named.conduit"), "plot named {\n}\n".into()).unwrap()
}

#[test]
fn face_placement_requires_an_explicit_valid_name_without_changing_source() {
    let kinds = editor()
        .authoring_catalog()
        .unwrap()
        .into_iter()
        .filter(|entry| entry.authorable && entry.contract.kind_id.as_str().starts_with("face/"))
        .map(|entry| entry.contract.kind_id)
        .collect::<Vec<_>>();
    assert!(!kinds.is_empty());
    for kind in kinds {
        let mut editor = editor();
        let before = editor.view();
        assert!(matches!(
            editor.place_palette_kind(0, &kind),
            Err(PlotEditorError::InvalidConfiguration(_))
        ));
        assert_eq!(editor.view(), before);
        for label in ["   ", "Room\ntemperature", ""] {
            assert!(matches!(
                editor.place_palette_kind_with_label(0, &kind, Some(label)),
                Err(PlotEditorError::InvalidConfiguration(_))
            ));
            assert_eq!(editor.view(), before);
        }
    }
}

#[test]
fn data_name_is_checked_configuration_and_changes_authored_identity() {
    let mut first = editor();
    let label = "Boiler \"flow\" \\ return";
    first
        .place_palette_kind_with_label(0, &kind_id("face/text"), Some(label))
        .unwrap();
    assert!(first
        .view()
        .source
        .contains("face/text(\"Boiler \\\"flow\\\" \\\\ return\""));
    let expanded = first.expand_plot_for_authoring("named").unwrap();
    let field = expanded
        .expanded
        .gears
        .iter()
        .find(|gear| gear.kind_id == kind_id("face/text"))
        .unwrap()
        .configuration
        .iter()
        .find(|field| field.key.as_str() == "label")
        .unwrap();
    assert_eq!(field.value, ConfigurationValue::Text(label.into()));

    let mut second = editor();
    second
        .place_palette_kind_with_label(0, &kind_id("face/text"), Some("Boiler pressure"))
        .unwrap();
    assert_ne!(
        first.view().checked.source_document_id,
        second.view().checked.source_document_id
    );
}

#[test]
fn zero_body_admits_the_callers_name_and_refuses_unnamed_face_placement_atomically() {
    use crate::{
        PatchbayEdit, PatchbayEditBasis, PatchbayInvocationOutcome, PatchbayRefusal, PlotCandidate,
        ZeroBodyFrontDoor,
    };
    use conduit_core::{BootId, HostId, SignId};
    let mut session = ZeroBodyFrontDoor::with_identity(
        crate::host_adapter::test_host_adapter_arc(),
        HostId::from("named/host"),
        BootId::from("named/boot"),
    )
    .unwrap();
    let plot = PlotCandidate::from_source(
        "Named",
        "named.conduit",
        "plot named {\n}\n",
        "named data",
        SignId::from("named/source"),
        1,
    )
    .unwrap();
    let plot_id = plot.checked_plot_id.clone();
    session.add_plot(plot).unwrap();
    session.open_plot(&plot_id, session.revision()).unwrap();
    let before = session.opened_plot_document().unwrap();
    let graph = session
        .opened_plot_editor()
        .unwrap()
        .patchbay_graph_for_authoring("named")
        .unwrap();
    let basis = PatchbayEditBasis::new(
        before.checked.source_document_id.clone().unwrap(),
        before.revision,
        graph.expanded_plot_id,
    )
    .unwrap();
    let missing = PatchbayEdit::PlaceGear {
        basis: basis.clone(),
        kind_id: "face/text".into(),
        data_label: None,
    };
    assert_eq!(
        session.apply_opened_plot_edit(&missing),
        PatchbayInvocationOutcome::Refused(PatchbayRefusal::InvalidConfiguration)
    );
    assert_eq!(session.opened_plot_document().unwrap(), before);
    let named = PatchbayEdit::PlaceGear {
        basis,
        kind_id: "face/text".into(),
        data_label: Some("Room status".into()),
    };
    assert_eq!(
        session.apply_opened_plot_edit(&named),
        PatchbayInvocationOutcome::Succeeded
    );
    assert!(session
        .opened_plot_document()
        .unwrap()
        .source
        .contains("face/text(\"Room status\""));
}

#[test]
fn each_authorable_face_kind_can_be_constructed_with_an_explicit_name() {
    let kinds = editor()
        .authoring_catalog()
        .unwrap()
        .into_iter()
        .filter(|entry| entry.authorable && entry.contract.kind_id.as_str().starts_with("face/"))
        .map(|entry| entry.contract.kind_id)
        .collect::<Vec<_>>();
    assert!(
        !kinds.is_empty(),
        "the authoring profile contains Face constructors"
    );
    for kind in kinds {
        let mut editor = editor();
        assert!(
            matches!(
                editor.place_palette_kind(0, &kind),
                Err(PlotEditorError::InvalidConfiguration(_))
            ),
            "{} admitted unnamed data",
            kind.as_str()
        );
        editor
            .place_palette_kind_with_label(0, &kind, Some("Room condition"))
            .unwrap_or_else(|error| {
                panic!("{} refused a named constructor: {error}", kind.as_str())
            });
    }
}

#[test]
fn ordinary_palette_places_and_wires_the_dsp_playback_chain() {
    use conduit_semantic_catalog::{AUDIO_PLAY_KIND, AUDIO_RENDER_DEMAND_KIND, DSP_DEMAND_KIND};

    let mut editor = editor();
    let catalogue = editor.authoring_catalog().unwrap();
    for (revision, kind) in [AUDIO_RENDER_DEMAND_KIND, DSP_DEMAND_KIND, AUDIO_PLAY_KIND]
        .into_iter()
        .enumerate()
    {
        let identity = kind_id(kind);
        let entry = catalogue
            .iter()
            .find(|entry| entry.contract.kind_id == identity)
            .unwrap();
        assert!(entry.authorable, "checked palette entry for {kind}");
        editor
            .place_palette_kind(revision as u64, &identity)
            .unwrap();
    }

    let port_identity = |graph: &crate::PatchbayGraph, kind, output: bool| {
        let gear = graph
            .gears
            .iter()
            .find(|gear| gear.kind_id == kind_id(kind))
            .unwrap();
        let ports = if output { &gear.outputs } else { &gear.inputs };
        ports[0].identity.clone()
    };
    let graph = editor.patchbay_graph_for_authoring("named").unwrap();
    let clock = port_identity(&graph, AUDIO_RENDER_DEMAND_KIND, true);
    let sound = port_identity(&graph, AUDIO_PLAY_KIND, false);
    let candidates = editor
        .authoring_connections(3, &graph.expanded_plot_id, &clock)
        .unwrap();
    assert!(candidates
        .iter()
        .any(|candidate| candidate.sink_identity == sound
            && !candidate.compatible
            && candidate.diagnostic.is_some()));

    for (revision, source, sink) in [
        (3, AUDIO_RENDER_DEMAND_KIND, DSP_DEMAND_KIND),
        (4, DSP_DEMAND_KIND, AUDIO_PLAY_KIND),
    ] {
        let graph = editor.patchbay_graph_for_authoring("named").unwrap();
        let source = port_identity(&graph, source, true);
        let sink = port_identity(&graph, sink, false);
        editor
            .connect_ports(revision, &graph.expanded_plot_id, &source, &sink)
            .unwrap();
    }

    let source = editor.view().source;
    let reopened = PlotEditor::from_source(PathBuf::from("named.conduit"), source.clone()).unwrap();
    assert_eq!(reopened.view().source, source);
    let graph = reopened.patchbay_graph_for_authoring("named").unwrap();
    assert_eq!(graph.gears.len(), 3);
    assert_eq!(graph.cords.len(), 2);
}

#[test]
fn gain_distinguishes_pcm_from_scalar_before_source_edits() {
    use conduit_semantic_catalog::{
        AUDIO_CONTINUOUS_TONE_KIND, AUDIO_GAIN_KIND, DSP_DEMAND_KIND, SCALAR_LITERAL_KIND,
    };

    let mut editor = editor();
    for (revision, kind) in [
        DSP_DEMAND_KIND,
        AUDIO_GAIN_KIND,
        SCALAR_LITERAL_KIND,
        AUDIO_CONTINUOUS_TONE_KIND,
    ]
    .into_iter()
    .enumerate()
    {
        editor
            .place_palette_kind(revision as u64, &kind_id(kind))
            .unwrap();
    }
    let graph = editor.patchbay_graph_for_authoring("named").unwrap();
    let gear = |kind| {
        graph
            .gears
            .iter()
            .find(|gear| gear.kind_id == kind_id(kind))
            .unwrap()
    };
    let gain = gear(AUDIO_GAIN_KIND);
    assert_eq!(gain.inputs.len(), 2);
    for (kind, target) in [
        (DSP_DEMAND_KIND, None),
        (AUDIO_CONTINUOUS_TONE_KIND, Some("source-audio")),
        (SCALAR_LITERAL_KIND, Some("amplitude")),
    ] {
        let output = &gear(kind).outputs[0].identity;
        let candidates = editor
            .authoring_connections(4, &graph.expanded_plot_id, output)
            .unwrap();
        for input in &gain.inputs {
            let candidate = candidates
                .iter()
                .find(|item| item.sink_identity == input.identity)
                .unwrap();
            let compatible = Some(input.descriptor.port_id.as_str()) == target;
            assert_eq!(
                candidate.compatible, compatible,
                "{kind} {input:?} {candidate:?}"
            );
            if !compatible {
                assert!(candidate.diagnostic.is_some());
                let before = editor.view();
                assert!(editor
                    .connect_ports(4, &graph.expanded_plot_id, output, &input.identity)
                    .is_err());
                assert_eq!(editor.view(), before);
            }
        }
    }
}

#[test]
fn current_pitch_and_recurring_cadence_connect_to_distinct_tone_inputs() {
    use conduit_semantic_catalog::AUDIO_CONTINUOUS_TONE_KIND;
    let mut editor = PlotEditor::from_source(
        PathBuf::from("instrument.conduit"),
        "plot instrument {\n    pitch: keep Frequency(440Hz) for this play\n}\n".into(),
    )
    .unwrap();
    assert!(
        editor.view().checked.diagnostics.is_empty(),
        "{:?}",
        editor.view().checked.diagnostics
    );
    editor
        .place_palette_kind(0, &kind_id("time/every"))
        .unwrap();
    editor
        .place_palette_kind(1, &kind_id(AUDIO_CONTINUOUS_TONE_KIND))
        .unwrap();
    for (revision, source, sink) in [
        (2, conduit_core::STATE_VALUE_KIND, "frequency"),
        (3, "time/every", "cadence"),
    ] {
        let graph = editor.patchbay_graph_for_authoring("instrument").unwrap();
        let gear = |kind| {
            graph
                .gears
                .iter()
                .find(|g| g.kind_id == kind_id(kind))
                .unwrap()
        };
        let output = &gear(source).outputs[0].identity;
        let input = &gear(AUDIO_CONTINUOUS_TONE_KIND)
            .inputs
            .iter()
            .find(|p| p.descriptor.port_id.as_str() == sink)
            .unwrap()
            .identity;
        editor
            .connect_ports(revision, &graph.expanded_plot_id, output, input)
            .unwrap();
    }
    let expanded = editor.expand_plot("instrument").unwrap();
    assert_eq!(expanded.connections.len(), 2);
}
