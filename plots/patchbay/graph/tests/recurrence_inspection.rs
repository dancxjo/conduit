use conduit_core::{CheckedValueContract, PortTemporal};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ExpandedAuthoringPlot, ProfileCatalog, StartupCatalog,
};
use patchbay_graph::{PatchbayGraph, PatchbayGraphError};

const OWNER: &str = include_str!("../../../../semantics/audio/dsp/one-pole.conduit");
const RECURRENCE: &str = include_str!("../../../../semantics/audio/dsp/one-pole-stream.conduit");

fn expand_filter(entry: &str, initial: i32) -> ExpandedAuthoringPlot {
    let (types, equation) = OWNER.split_once("plot dsp/one-pole (").unwrap();
    let declarations = format!("{types}\n{}", RECURRENCE.split_once("plot ").unwrap().0);
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    let checked = check_syntax_document(&parse_syntax_document(&declarations), &startup).unwrap();
    let ty = &checked
        .native_types
        .iter()
        .find(|ty| ty.name == "PoleMessage")
        .unwrap()
        .value_type;
    let contract =
        CheckedValueContract::new(ty.profile().unwrap().value_kind().clone(), 32768, vec![])
            .unwrap();
    conduit_semantic_catalog::install_value_pair_kind(
        &contract,
        ty,
        &contract,
        ty,
        &mut startup,
        &mut profiles,
    )
    .unwrap();
    let equation = equation.replace("...|", "");
    let source = format!(
        "with data/pair/paired as PolePair\n{types}\n{RECURRENCE}\nplot pole/equation ({equation}\n         plot instrument (\n >> commands: PoleMessage...| <= 32768B\n frames: PoleMessage...| <= 32768B >>\n) {{\n         filter: pole/scan(initial = state(samples({{low: {initial}, high: 0, history: {initial}, remaining: 8}})))\n         commands >> filter.commands\n filter.frames >> frames\n}}\n"
    );
    let checked = check_syntax_document(&parse_syntax_document(&source), &startup).unwrap();
    expand_canonical_plot_for_authoring(&checked, entry, &profiles).unwrap()
}

#[test]
fn authored_filter_exposes_the_play_state_boundary_and_rejects_a_stale_selection() {
    let mut authored = expand_filter("instrument", 0);
    let graph = PatchbayGraph::from_authoring(&authored).unwrap();
    let gear = graph
        .gears
        .iter()
        .find(|gear| gear.kind_id.as_str() == "flow/scan")
        .unwrap();
    let activation = gear.activation.as_ref().unwrap();
    assert_eq!(activation.child_plot, "pole/combine");
    assert_eq!(activation.maximum_items, 64);
    assert_eq!(
        activation.accumulator_kind.as_ref(),
        Some(&gear.outputs[0].descriptor.value_kind)
    );
    assert_eq!(
        gear.inputs[0].descriptor.temporal,
        PortTemporal::Flow { closes: true }
    );
    assert_eq!(
        gear.outputs[0].descriptor.temporal,
        PortTemporal::Flow { closes: true }
    );
    let facts = graph.inspect(&gear.identity).unwrap().exact_facts;
    assert!(facts
        .iter()
        .any(|fact| fact.starts_with("play-accumulator=")));
    assert!(facts.iter().any(|fact| fact.starts_with("initial-digest=")));

    let changed = PatchbayGraph::from_authoring(&expand_filter("instrument", 4000)).unwrap();
    let updated = changed
        .gears
        .iter()
        .find(|candidate| candidate.identity == gear.identity)
        .unwrap()
        .activation
        .as_ref()
        .unwrap();
    assert_eq!(
        updated.child_checked_plot_id,
        activation.child_checked_plot_id
    );
    assert_ne!(updated.initial_digest, activation.initial_digest);
    let retained = graph.subject_ref(&gear.identity).unwrap();
    assert_eq!(
        changed.resolve_subject_ref(&retained),
        Err(PatchbayGraphError::StaleGraphBasis)
    );
    authored.expanded.activations[0]
        .initial_accumulator_bytes
        .as_mut()
        .unwrap()[0] ^= 1;
    assert_eq!(
        PatchbayGraph::from_authoring(&authored).unwrap_err(),
        PatchbayGraphError::InvalidSourceProvenance
    );
}

#[test]
fn instrument_stream_keeps_filter_history_behind_its_signal_fore() {
    let authored = expand_filter("dsp/one-pole-stream", 0);
    let graph = PatchbayGraph::from_authoring(&authored).unwrap();
    let [command] = graph.front_inputs.as_slice() else {
        panic!("one synchronized signal and control input");
    };
    let [signal] = graph.front_outputs.as_slice() else {
        panic!("one filter outcome output");
    };
    let scan = graph
        .gears
        .iter()
        .find_map(|gear| gear.activation.as_ref())
        .unwrap();
    assert_eq!(scan.child_plot, "pole/combine");
    assert_eq!(scan.maximum_items, 64);
    assert_ne!(
        scan.accumulator_kind.as_ref(),
        Some(&command.descriptor.value_kind)
    );
    assert_ne!(
        scan.accumulator_kind.as_ref(),
        Some(&signal.descriptor.value_kind)
    );
}
