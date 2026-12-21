//! Exercise the installed owner's combined IMAGE entrance with a real local model.
use super::*;
use conduit_std_offers::{
    AmbientFaceProjection, AMBIENT_CLOCK_SOURCE_IMPLEMENTATION, AMBIENT_CLOCK_SOURCE_RESOURCE,
    AMBIENT_HOME_SOURCE_BASE, RESIDENT_CHAT_WORKSPACE_BYTES, TIME_EVERY_IMPLEMENTATION,
};

#[test]
#[ignore = "requires the selected local Ollama model"]
fn clock_and_chat_share_the_selected_face_base() {
    let weather = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = weather.local_addr().unwrap();
    let adapter = discover();
    let projection = AmbientFaceProjection::Clock;
    let source_kind = conduit_semantic_catalog::AMBIENT_CLOCK_KIND;
    let face_kind = projection.kind();
    let face_implementation = projection.implementation();
    let workspace = conduit_semantic_catalog::ambient_home_workspace_bytes().unwrap();
    let mut equipment = chat_equipment(RESIDENT_CHAT_WORKSPACE_BYTES + workspace as usize, 2);
    equipment.push_str(&format!(
        r#"  base = {{kind: "{AMBIENT_HOME_SOURCE_BASE}", implementation: "{AMBIENT_CLOCK_SOURCE_IMPLEMENTATION}", initialization: {{timezone: "America/Los_Angeles", weather_endpoint: "{endpoint}", source_pool: "ambient/source", memory_pool: "ambient/worker-memory", provider_access: "operator-admitted", photo_source: "disabled"}}}}
  capability = {{kind: "time/every", pinned_implementation: "{TIME_EVERY_IMPLEMENTATION}"}}
  capability = {{kind: "{source_kind}", pinned_implementation: "{AMBIENT_CLOCK_SOURCE_IMPLEMENTATION}"}}
  capability = {{kind: "{face_kind}", pinned_implementation: "{face_implementation}"}}
  need = {{id: "ambient/source", class: "{AMBIENT_CLOCK_SOURCE_RESOURCE}", slots: 1, bytes: 8192}}
  need = {{id: "ambient/worker-memory", class: "conduit.resource/runtime-memory@1", slots: 67108864, bytes: 67108864}}
"#
    ));
    let source = model_source(adapter.offer(), &equipment)
        .replace("heap_arena_bytes: 67108864", "heap_arena_bytes: 134217728");
    let catalog = conduit_workspace_make::catalog();
    let checked = check_host_configuration(
        parse_host_configuration_conduit(&source).unwrap(),
        &catalog,
        &conduit_workspace_make::package_set(),
    )
    .unwrap();
    let image = image(&source);
    let config = StdHostConfig {
        host_id: "host/clock-chat".into(),
        boot_id: "boot/clock-chat".into(),
        offer_generation: OfferGeneration(1),
    };
    let offer = conduit_std_offers::ambient_clock_source_offer().unwrap();
    let requirement = &offer.authority_requirements[0];
    let grant = conduit_core::AuthorityGrant {
        grant_id: "grant/fixture-clock".into(),
        contract_id: requirement.contract_id.clone(),
        host_call_contract_id: requirement.host_call_contract_id.clone(),
        subject_kind: offer.kind_id,
        host_id: config.host_id.clone(),
        boot_id: config.boot_id.clone(),
        capability_id: offer.capability_id,
    };
    let chat = resident_chat();
    let body = conduit_body::Body::born(
        chat.expanded.source_document_id.clone(),
        chat.expanded.checked_plot_id.clone(),
        1,
        "sign/clock-chat-born".into(),
    )
    .unwrap();
    // SAFETY: this fixture owns the bound loopback endpoint and its exact grant.
    // No photo acquisition or physical playback is selected.
    let host = unsafe {
        StdHost::from_selected_ambient_owner_image_with_conversation(
            config,
            &image,
            &catalog,
            &checked,
            None,
            grant,
            || panic!("clock-only source requested photographs"),
            None,
            None,
            None,
            crate::ambient_home_observation::AmbientConversationEquipment {
                local_model: Some(Box::new(adapter)),
                body: Some(body.body_id),
            },
        )
    }
    .unwrap();
    for kind in [
        source_kind,
        face_kind,
        conduit_chat::COMMITTED_CHAT_TURNS_FACE_KIND,
    ] {
        assert!(
            host.advertisement()
                .capabilities
                .iter()
                .any(|offer| offer.kind_id.as_str() == kind),
            "missing {kind}"
        );
    }
    chat_plan(&host, &chat);
}
