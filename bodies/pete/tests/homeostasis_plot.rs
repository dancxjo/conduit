use conduit_core::{ConfigurationValue, StructuredInfoTypeShape};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ProfileCatalog, StartupCatalog,
};

const SOURCE: &str = conduit_pete::HOMEOSTASIS_PLOT_SOURCE;

#[test]
fn homeostasis_composes_policy_and_exact_observation_assembly() {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    conduit_semantic_catalog::install_experience_catalogs(&mut startup, &mut profile).unwrap();
    conduit_pete::install_homeostasis_catalogs(&mut startup, &mut profile).unwrap();
    let parsed = parse_syntax_document(SOURCE);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let checked = check_syntax_document(&parsed, &startup).unwrap();
    let authored =
        expand_canonical_plot_for_authoring(&checked, "pete-homeostasis", &profile).unwrap();
    assert_eq!(authored.expanded.gears.len(), 3);
    let assembly = authored
        .expanded
        .gears
        .iter()
        .find(|gear| gear.kind_id.as_str() == conduit_pete::HOMEOSTASIS_ASSEMBLY_KIND)
        .unwrap();
    let policy = authored
        .expanded
        .gears
        .iter()
        .find(|gear| {
            gear.kind_id
                .as_str()
                .starts_with("conduitese/pure-expression/")
        })
        .unwrap();
    assert_eq!(assembly.inputs.len(), 8);
    assert_eq!(assembly.outputs.len(), 1);
    assert_eq!(assembly.configuration.len(), 7);
    assert!(assembly
        .inputs
        .iter()
        .any(|port| port.port_id.as_str() == "reduction_at"));
    assert!(authored.expanded.connections.iter().any(|connection| {
        connection.source_gear_id == policy.gear_id
            && connection.sink_gear_id == assembly.gear_id
            && connection.sink_port_id.as_str() == "energy"
    }));
    assert!(assembly.configuration.iter().any(|entry| {
        entry.key == "policy-revision"
            && entry.value
                == ConfigurationValue::Text("conduit.pete/homeostasis-thresholds@1".into())
    }));
    for forbidden in [
        "host/",
        "provider/",
        "authority",
        "dock",
        "prompt",
        "hungry",
    ] {
        assert!(!SOURCE.contains(forbidden), "plot leaked {forbidden}");
    }
}

#[test]
fn observation_inputs_keep_domain_values_typed() {
    let types = conduit_pete::homeostasis_registered_types();
    let power = &types
        .iter()
        .find(|(name, _)| *name == "PetePowerObservation")
        .unwrap()
        .1;
    let thermal = &types
        .iter()
        .find(|(name, _)| *name == "PeteThermalObservation")
        .unwrap()
        .1;
    assert!(contains_leaf(power, "value/bool"));
    assert!(contains_leaf(power, "value/count"));
    assert!(contains_leaf(thermal, "value/scalar"));
    assert!(contains_variant(power, "present"));
    assert!(contains_variant(power, "missing"));
    assert!(contains_variant(power, "unavailable"));
}

fn contains_leaf(value: &conduit_core::StructuredInfoType, identity: &str) -> bool {
    match value.shape() {
        StructuredInfoTypeShape::Leaf(kind) => kind.as_str() == identity,
        StructuredInfoTypeShape::Nominal { representation, .. } => {
            contains_leaf(representation, identity)
        }
        StructuredInfoTypeShape::Collection { element, .. }
        | StructuredInfoTypeShape::Sequence { element, .. } => contains_leaf(element, identity),
        StructuredInfoTypeShape::Record { fields, .. } => fields
            .iter()
            .any(|field| contains_leaf(field.value_type(), identity)),
        StructuredInfoTypeShape::Variant { cases, .. } => cases
            .iter()
            .any(|case| contains_leaf(case.payload_type(), identity)),
    }
}

fn contains_variant(value: &conduit_core::StructuredInfoType, tag: &str) -> bool {
    match value.shape() {
        StructuredInfoTypeShape::Leaf(_) => false,
        StructuredInfoTypeShape::Nominal { representation, .. } => {
            contains_variant(representation, tag)
        }
        StructuredInfoTypeShape::Collection { element, .. }
        | StructuredInfoTypeShape::Sequence { element, .. } => contains_variant(element, tag),
        StructuredInfoTypeShape::Record { fields, .. } => fields
            .iter()
            .any(|field| contains_variant(field.value_type(), tag)),
        StructuredInfoTypeShape::Variant { cases, .. } => cases
            .iter()
            .any(|case| case.tag() == tag || contains_variant(case.payload_type(), tag)),
    }
}
