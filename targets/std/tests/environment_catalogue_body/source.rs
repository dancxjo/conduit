//! Adapt only test metadata around the exact merged application Sources.
use conduit_core::*;
use conduit_plot::{ExpandedAuthoringPlot, PortableExpressionProgram};
pub const SEED_BYTES: u32 = super::catalogue_source::MAXIMUM_SEED_BYTES;
pub struct Compiled {
    pub plot: ExpandedAuthoringPlot,
    pub value_type: StructuredInfoType,
    pub initial: StructuredInfoValue,
    pub state_offer: CapabilityOffer,
    pub pure_offers: Vec<CapabilityOffer>,
}
pub fn compile(reference: Option<&BoundedResourceRef>) -> Compiled {
    let application = match reference {
        Some(reference) => super::catalogue_source::checkpoint(reference),
        None => super::catalogue_source::read_only(),
    }
    .unwrap();
    prepared(application.plot, application.value_type)
}
fn prepared(plot: ExpandedAuthoringPlot, value_type: StructuredInfoType) -> Compiled {
    let seed = plot
        .expanded
        .gears
        .iter()
        .find(|gear| gear.kind_id.as_str() == STATE_VALUE_KIND)
        .unwrap();
    let configured = seed
        .configuration
        .iter()
        .find(|entry| entry.key == "initial")
        .unwrap();
    let ConfigurationValue::Structured(value) = &configured.value else {
        panic!("typed seed");
    };
    let initial = StructuredInfoValue::from_canonical_bytes(value.canonical_value()).unwrap();
    assert_eq!(initial.value_type(), &value_type);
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
        .filter_map(|gear| {
            let entry = gear
                .configuration
                .iter()
                .find(|entry| entry.key == "program")?;
            let ConfigurationValue::Text(encoded) = &entry.value else {
                panic!("checked program");
            };
            let program = PortableExpressionProgram::from_canonical_hex(encoded).unwrap();
            Some(conduit_std_offers::pure_expression_local_offer(&program).unwrap())
        })
        .collect();
    Compiled {
        plot,
        value_type,
        initial,
        state_offer,
        pure_offers,
    }
}
/// Supplementary file-readback meaning, independently checked. The merged
/// read-only Source is used unchanged for recovery; this auxiliary Source adds
/// a read operation without any cord from its reference input into the seed.
pub fn file_readback(reference: &BoundedResourceRef) -> Compiled {
    use conduit_plot::{ProfileCatalog, StartupCatalog};
    let hex = reference
        .encode()
        .unwrap()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let text = format!("plot recorder-catalog (\n >> reference: ResourceRef\n json: JsonText >>\n current: $ResourceRef? >>\n) {{\n seed: keep ResourceRef? <= 1KiB for life\n read: resource/read-json-snapshot(\"{hex}\")\n reference >> read.source\n read.value >> json\n seed >> current\n}}\n");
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
    let contract = conduit_semantic_catalog::resource_snapshot_semantic_contract(false);
    startup
        .insert_fore(contract.kind_id.as_str(), contract.checked_front())
        .unwrap();
    startup
        .insert(conduit_plot::KindSignature {
            kind: "state/latest".into(),
            startup_parameters: vec![],
        })
        .unwrap();
    let checked =
        conduit_plot::check_syntax_document(&conduit_plot::parse_syntax_document(&text), &startup)
            .unwrap();
    let plot =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, "recorder-catalog", &profiles)
            .unwrap();
    let original = compile(None);
    let seed = |plot: &ExpandedAuthoringPlot| {
        plot.expanded
            .gears
            .iter()
            .find(|gear| gear.kind_id.as_str() == STATE_VALUE_KIND)
            .unwrap()
            .gear_id
            .clone()
    };
    assert_eq!(seed(&plot), seed(&original.plot));
    prepared(plot, original.value_type)
}
