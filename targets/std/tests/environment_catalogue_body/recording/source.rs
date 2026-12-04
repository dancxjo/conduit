//! Checked chunk Source uses existing JSON/State/Some implementations only.
use super::super::{catalogue_source, source::Compiled};
use conduit_core::*;
use conduit_plot::{ProfileCatalog, StartupCatalog};
pub(super) fn chunk(reference: &BoundedResourceRef) -> Compiled {
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    startup
        .insert_value_kind_alias("ResourceRef", kind_id(RESOURCE_REFERENCE_INFO_ID))
        .unwrap();
    startup
        .insert_value_kind_alias("JsonText", kind_id(conduit_web::JSON_TEXT_INFO_ID))
        .unwrap();
    conduit_semantic_catalog::install_resource_snapshot_catalogs(&mut startup, &mut profiles)
        .unwrap();
    let contract = conduit_semantic_catalog::resource_snapshot_semantic_contract(true);
    startup
        .insert_fore(contract.kind_id.as_str(), contract.checked_front())
        .unwrap();
    startup
        .insert(conduit_plot::KindSignature {
            kind: "state/latest".into(),
            startup_parameters: vec![],
        })
        .unwrap();
    let hex = reference
        .encode()
        .unwrap()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let source =
        include_str!("../../../../../bodies/environment/profiles/chunk-checkpoint.conduit")
            .replace("@REFERENCE@", &hex);
    let checked = conduit_plot::check_syntax_document(
        &conduit_plot::parse_syntax_document(&source),
        &startup,
    )
    .unwrap();
    let plot =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, "recorder-chunk", &profiles)
            .unwrap();
    let seed = plot
        .expanded
        .gears
        .iter()
        .find(|g| g.kind_id.as_str() == STATE_VALUE_KIND)
        .unwrap();
    let ConfigurationValue::Structured(initial) = &seed
        .configuration
        .iter()
        .find(|c| c.key == "initial")
        .unwrap()
        .value
    else {
        panic!("typed initial")
    };
    let initial = StructuredInfoValue::from_canonical_bytes(initial.canonical_value()).unwrap();
    let value_type = initial.value_type().clone();
    let state_offer = conduit_std_offers::state_value_durable_std_offer(
        seed.startup_parameters[0].value_type.as_str(),
        &value_type,
        &initial,
    )
    .unwrap();
    let pure_offers = plot
        .expanded
        .gears
        .iter()
        .filter_map(|g| {
            let ConfigurationValue::Text(encoded) =
                &g.configuration.iter().find(|c| c.key == "program")?.value
            else {
                panic!("program")
            };
            let program =
                conduit_plot::PortableExpressionProgram::from_canonical_hex(encoded).unwrap();
            Some(conduit_std_offers::pure_expression_local_offer(&program).unwrap())
        })
        .collect();
    // Both Sources use ordinary optional references, but have distinct authored
    // state identity. Compilation alone is not execution or a committed Ref.
    assert_ne!(
        plot.expanded.source_document_id,
        catalogue_source::read_only()
            .unwrap()
            .plot
            .expanded
            .source_document_id
    );
    Compiled {
        plot,
        value_type,
        initial,
        state_offer,
        pure_offers,
    }
}
