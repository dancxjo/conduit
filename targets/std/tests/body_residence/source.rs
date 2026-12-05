//! Neutral authored meaning only. The exact seed entry/gear and 1KiB contract
//! are shared by publication and read-only recovery; no direct-reference input.
use conduit_core::*;
use conduit_plot::{
    ExpandedAuthoringPlot, PortableExpressionProgram, ProfileCatalog, StartupCatalog,
};

pub const SEED_BYTES: u32 = 1024;
const READ: &str = "plot residence (\n current: $ResourceRef? >>\n) {\n seed: keep ResourceRef? <= 1KiB for life\n seed >> current\n}\n";
const WRITE: &str = "plot present-reference (\n >> reference: ResourceRef\n selected: ResourceRef? >>\n) {\n reference >> (some(.)) >> selected\n}\nplot residence (\n >> json: JsonText\n current: $ResourceRef? >>\n) {\n publication: resource/publish-json-snapshot(\"@REFERENCE@\")\n present: present-reference\n seed: keep ResourceRef? <= 1KiB for life\n json >> publication.source\n publication.value >> present.reference\n present.selected >> seed\n seed >> current\n}\n";

pub struct Compiled {
    pub plot: ExpandedAuthoringPlot,
    pub value_type: StructuredInfoType,
    pub initial: StructuredInfoValue,
    pub state_offer: CapabilityOffer,
    pub pure_offers: Vec<CapabilityOffer>,
}
pub fn compile(reference: Option<&BoundedResourceRef>) -> Compiled {
    let source = reference
        .map(|r| {
            WRITE.replace(
                "@REFERENCE@",
                &r.encode()
                    .unwrap()
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>(),
            )
        })
        .unwrap_or_else(|| READ.into());
    compile_text(&source)
}

#[allow(dead_code)] // Used by the separate recording IMAGE proof target.
pub fn compile_recording(reference: &BoundedResourceRef) -> Compiled {
    let reference = reference
        .encode()
        .unwrap()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    compile_text(
        &WRITE
            .replace("@REFERENCE@", &reference)
            .replace("json: JsonText", "json: RecordingChunk <= 4096B")
            .replace(
                "resource/publish-json-snapshot",
                "environment/publish-recording-chunk",
            ),
    )
}

pub fn compile_readback(reference: &BoundedResourceRef) -> Compiled {
    let reference = reference
        .encode()
        .unwrap()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    compile_text(&format!("plot residence (\n >> reference: ResourceRef\n json: JsonText >>\n current: $ResourceRef? >>\n) {{\n seed: keep ResourceRef? <= 1KiB for life\n read: resource/read-json-snapshot(\"{reference}\")\n reference >> read.source\n read.value >> json\n seed >> current\n}}\n"))
}

fn compile_text(source: &str) -> Compiled {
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
    conduit_semantic_catalog::install_environment_recording_publish_kind(
        &mut startup,
        &mut profiles,
    )
    .unwrap();
    for publish in [true, false] {
        let contract = conduit_semantic_catalog::resource_snapshot_semantic_contract(publish);
        startup
            .insert_fore(contract.kind_id.as_str(), contract.checked_front())
            .unwrap();
    }
    startup
        .insert(conduit_plot::KindSignature {
            kind: "state/latest".into(),
            startup_parameters: vec![],
        })
        .unwrap();
    let checked =
        conduit_plot::check_syntax_document(&conduit_plot::parse_syntax_document(source), &startup)
            .unwrap();
    let plot = conduit_plot::expand_canonical_plot_for_authoring(&checked, "residence", &profiles)
        .unwrap();
    let value_type =
        optional_info_type(StructuredInfoType::leaf(kind_id(RESOURCE_REFERENCE_INFO_ID)).unwrap())
            .unwrap();
    let seed = plot
        .expanded
        .gears
        .iter()
        .find(|g| g.kind_id.as_str() == STATE_VALUE_KIND)
        .unwrap();
    let entry = |key: &str| {
        &seed
            .configuration
            .iter()
            .find(|c| c.key == key)
            .unwrap()
            .value
    };
    assert_eq!(
        entry("maximum-bytes"),
        &ConfigurationValue::U64(SEED_BYTES.into())
    );
    assert_eq!(
        entry("retained-duration"),
        &ConfigurationValue::Text("body".into())
    );
    let ConfigurationValue::Structured(encoded) = entry("initial") else {
        panic!("canonical State initializer")
    };
    let initial = StructuredInfoValue::from_canonical_bytes(encoded.canonical_value()).unwrap();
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
            let ConfigurationValue::Text(program) = &gear
                .configuration
                .iter()
                .find(|c| c.key == "program")?
                .value
            else {
                return None;
            };
            let program = PortableExpressionProgram::from_canonical_hex(program).unwrap();
            assert_eq!(program.output_type, value_type);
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
