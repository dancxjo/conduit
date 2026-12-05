//! Typed recorder meaning, independent of Host selection or storage authority.
use conduit_core::{kind_id, FrontValueLocation, KindSemanticLaw, RESOURCE_REFERENCE_INFO_ID};
use conduit_dht11_observation::recording::MAXIMUM_CHUNK_BYTES;
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ProfileCatalog, StartupCatalog,
};
use conduit_semantic_catalog::{
    environment_recording_publish_kind, install_environment_recording_publish_kind,
    ENVIRONMENT_RECORDING_PUBLISH_KIND, ENVIRONMENT_RECORDING_PUBLISH_REVISION,
    RECORDING_CHUNK_INFO_ID,
};

#[test]
fn recorder_fore_is_distinct_from_generic_json_and_has_an_exact_bound() {
    let kind = environment_recording_publish_kind().unwrap();
    assert_eq!(kind.kind_id.as_str(), ENVIRONMENT_RECORDING_PUBLISH_KIND);
    assert_eq!(
        kind.kind_contract_revision.as_str(),
        ENVIRONMENT_RECORDING_PUBLISH_REVISION
    );
    assert_eq!(kind.inputs.len(), 1);
    assert_eq!(kind.inputs[0].value_kind, kind_id(RECORDING_CHUNK_INFO_ID));
    assert_ne!(
        kind.inputs[0].value_kind,
        kind_id(conduit_web::JSON_TEXT_INFO_ID)
    );
    assert_eq!(
        kind.outputs[0].value_kind,
        kind_id(RESOURCE_REFERENCE_INFO_ID)
    );
    let contracts = kind
        .semantic_laws
        .iter()
        .find_map(|law| match law {
            KindSemanticLaw::ValueContracts(contracts) => Some(contracts),
            _ => None,
        })
        .unwrap();
    assert_eq!(contracts.len(), 1);
    assert_eq!(
        contracts[0].location,
        FrontValueLocation::Input(kind.inputs[0].port_id.clone())
    );
    assert_eq!(
        contracts[0].contract.maximum_bytes,
        MAXIMUM_CHUNK_BYTES as u32
    );
}

#[test]
fn authored_plot_accepts_recording_input_without_host_or_binding_facts() {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    startup
        .insert_value_kind_alias("ResourceRef", kind_id(RESOURCE_REFERENCE_INFO_ID))
        .unwrap();
    install_environment_recording_publish_kind(&mut startup, &mut profile).unwrap();
    let source = "plot recorder (\n >> chunk: RecordingChunk\n reference: ResourceRef >>\n) {\n publish: environment/publish-recording-chunk(\"semantic-generation\")\n chunk >> publish.source\n publish.value >> reference\n}\n";
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let expanded = expand_canonical_plot_for_authoring(&checked, "recorder", &profile).unwrap();
    assert_eq!(expanded.expanded.gears.len(), 1);
    assert_eq!(
        expanded.expanded.gears[0].kind_id.as_str(),
        ENVIRONMENT_RECORDING_PUBLISH_KIND
    );
}

#[test]
fn generic_json_cannot_feed_the_recording_fore() {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    startup
        .insert_value_kind_alias("ResourceRef", kind_id(RESOURCE_REFERENCE_INFO_ID))
        .unwrap();
    startup
        .insert_value_kind_alias("JsonText", kind_id(conduit_web::JSON_TEXT_INFO_ID))
        .unwrap();
    install_environment_recording_publish_kind(&mut startup, &mut profile).unwrap();
    let source = "plot recorder (\n >> chunk: JsonText\n reference: ResourceRef >>\n) {\n publish: environment/publish-recording-chunk(\"semantic-generation\")\n chunk >> publish.source\n publish.value >> reference\n}\n";
    if let Ok(checked) = check_syntax_document(&parse_syntax_document(source), &startup) {
        assert!(expand_canonical_plot_for_authoring(&checked, "recorder", &profile).is_err());
    }
}

#[test]
fn chunk_info_names_the_existing_canonical_recording_schema() {
    use conduit_dht11_observation::recording::{
        PreparedRecordingChunk, RecordingContext, RecordingDisposition,
    };
    let host = "fixture/sensor".into();
    let boot = "fixture/boot".into();
    let plan = "fixture/plan".into();
    let play = "fixture/play".into();
    let mut chunk = PreparedRecordingChunk::prepare(
        RecordingContext {
            host: &host,
            boot: &boot,
            plan: &plan,
            play: &play,
        },
        &conduit_dht11_observation::ObservationContract::prepare().unwrap(),
    )
    .unwrap();
    chunk
        .append(1, 1, RecordingDisposition::CaptureTimeout, None)
        .unwrap();
    assert!(chunk
        .seal()
        .unwrap()
        .starts_with(&format!("{{\"schema\":\"{RECORDING_CHUNK_INFO_ID}\",")));
}
