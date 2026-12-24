//! Source-level availability must match the installed State lifecycle.
use super::*;

fn expanded(cells: &str) -> conduit_plot::ExpandedCanonicalPlot {
    let source = format!("plot lifecycle {{\n{cells}\n}}\n");
    let syntax = conduit_plot::parse_syntax_document(&source);
    assert!(syntax.diagnostics.is_empty(), "{:?}", syntax.diagnostics);
    let mut startup = conduit_plot::StartupCatalog::new();
    startup
        .insert(conduit_plot::KindSignature {
            kind: "state/latest".into(),
            startup_parameters: vec![],
        })
        .unwrap();
    let checked = conduit_plot::check_syntax_document(&syntax, &startup).unwrap();
    conduit_plot::expand_canonical_plot_for_authoring(
        &checked,
        "lifecycle",
        &conduit_plot::ProfileCatalog::new(),
    )
    .unwrap()
    .expanded
}

#[test]
fn checked_keep_selects_exact_lifetime_even_with_identical_initializers() {
    for (suffix, expected) in [
        ("", StateLifetime::Step),
        (" for this step", StateLifetime::Step),
        (" for this play", StateLifetime::Play),
        (" for this wake", StateLifetime::Wake),
        (" for this boot", StateLifetime::Boot),
        (" for this body", StateLifetime::Body),
    ] {
        let plot = expanded(&format!("cell: keep Boolean(true){suffix}"));
        let offer = offer_for_expanded(&plot.gears[0]).unwrap().unwrap();
        assert_eq!(offer.state_retention.unwrap().maximum_lifetime, expected);
    }
    let plot = expanded(
        "play: keep Frequency(440Hz) for this play\nstep: keep Frequency(440Hz) for this step",
    );
    let offers = super::super::catalogs::offers_for_expanded_pure_expressions(&plot).unwrap();
    assert_eq!(offers.len(), 2);
    assert_ne!(offers[0].capability_id, offers[1].capability_id);
}

#[test]
fn explicit_play_and_plain_state_default_keep_their_browser_offer() {
    let expanded = expanded("cell: keep Boolean(true) for this play");
    let state = &expanded.gears[0];
    let offer = offer_for_expanded(state).unwrap().unwrap();
    assert_eq!(
        offer.implementation.implementation_id.as_str(),
        IMPLEMENTATION
    );
    let offers = super::super::catalogs::offers_for_expanded_pure_expressions(&expanded).unwrap();
    assert_eq!(offers.len(), 1);
    assert_eq!(offers[0].capability_id, offer.capability_id);
    let mut plain = state.clone();
    plain.configuration.retain(|entry| entry.key == "initial");
    assert_eq!(
        offer_for_expanded(&plain).unwrap().unwrap().capability_id,
        offer.capability_id
    );
}

#[test]
fn boolean_keep_for_life_offers_bounded_body_storage_without_an_editor() {
    let plot = expanded("flag: keep Boolean(true) for life");
    let offers = super::super::catalogs::offers_for_expanded_pure_expressions(&plot).unwrap();
    assert_eq!(offers.len(), 1);
    let offer = &offers[0];
    assert_eq!(offer.kind_id.as_str(), STATE_VALUE_KIND);
    assert_eq!(
        offer.implementation.implementation_id.as_str(),
        super::super::body_state::IMPLEMENTATION
    );
    assert_eq!(
        offer.state_retention.unwrap().maximum_lifetime,
        StateLifetime::Body
    );
    assert_eq!(offer.resource_requirements.len(), 1);
}
