use super::*;
use conduit_ai::{
    LocalModelKindProfile, LLM_GENERATE_REPLY_EVENTS_KIND, LOCAL_MODEL_REPLY_EVENTS_IMPLEMENTATION,
};
use conduit_host_make::{
    build_default_host_image, check_host_configuration, parse_host_configuration_conduit,
    BuildInputs, CapabilityIntent, ConfigurationBase, ResourceBudget,
};
use sha2::{Digest, Sha256};

mod reply_play;

#[test]
#[ignore = "requires already-local gemma3:latest in a live Ollama service"]
fn selected_ollama_image_initializes_the_exact_reply_event_back() {
    let model = "gemma3:latest";
    let endpoint = crate::hosted_local_model::DEFAULT_OLLAMA_ENDPOINT;
    let memory_mib = 8192;
    let adapter = OllamaDiscovery::discover_at(endpoint, model)
        .unwrap()
        .initialize(memory_mib, vec![LocalModelKindProfile::StreamGenerate])
        .unwrap();
    let digest = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(adapter.offer()).unwrap())
    );
    let mut source = parse_host_configuration_conduit(
        &include_str!("../../../profiles/linux-computer.host.conduit")
            .replace("clock/monotonic", "timer/monotonic"),
    )
    .unwrap();
    source.bases.push(ConfigurationBase {
        kind: OLLAMA_BASE_KIND.into(),
        implementation: Some(OLLAMA_PROVIDER_IMPLEMENTATION.into()),
        implementations: vec![],
        initialization: Some(
            serde_json::from_value(serde_json::json!({
                "endpoint": endpoint,
                "model": model,
                "model_memory_mib": memory_mib,
                "offer_sha256": digest,
            }))
            .unwrap(),
        ),
    });
    source.capabilities.push(CapabilityIntent {
        kind: LLM_GENERATE_REPLY_EVENTS_KIND.into(),
        pinned_implementation: Some(LOCAL_MODEL_REPLY_EVENTS_IMPLEMENTATION.into()),
    });
    source.capabilities.push(CapabilityIntent {
        kind: conduit_std_offers::tick_capability_offer()
            .kind_id
            .as_str()
            .into(),
        pinned_implementation: Some(conduit_std_offers::TICK_IMPLEMENTATION.into()),
    });
    for offer in [
        conduit_std_offers::generated_reply_speech_commit_offer(),
        conduit_std_offers::native_chat_literal_offer(),
        conduit_std_offers::native_chat_connection_offer(),
        conduit_std_offers::native_chat_authored_state_offer(),
    ] {
        source.capabilities.push(CapabilityIntent {
            kind: offer.kind_id.as_str().into(),
            pinned_implementation: Some(offer.implementation.implementation_id.as_str().into()),
        });
    }
    source.resources.push(ResourceBudget {
        id: "timer/main".into(),
        class: TIMER_RESOURCE_CLASS.into(),
        slots: 1,
        bytes: 512,
    });
    source.resources.extend(
        crate::hosted_local_model::resource_offers(&adapter.offer().limits)
            .into_iter()
            .map(|pool| ResourceBudget {
                id: pool.pool_id.as_str().into(),
                class: pool.class_id.as_str().into(),
                slots: pool.capacity_units,
                bytes: u64::from(pool.capacity_units),
            }),
    );
    let catalog = conduit_workspace_make::catalog();
    let packages = conduit_workspace_make::package_set();
    let checked = check_host_configuration(source, &catalog, &packages).unwrap();
    let (image, _) = build_default_host_image(
        checked.profile().clone(),
        &catalog,
        &packages,
        &BuildInputs {
            source_identity: "fixture/checked-ollama-replies".into(),
            toolchain_available: true,
        },
    )
    .unwrap();
    let mut host = StdHost::from_selected_timer_and_audio_image(
        StdHostConfig {
            host_id: "host/checked-ollama-replies".into(),
            boot_id: "boot/checked-ollama-replies".into(),
            offer_generation: OfferGeneration(1),
        },
        &image,
        &catalog,
        &checked,
        None,
    )
    .unwrap();
    assert_eq!(host.local_model.as_ref().unwrap().offer(), adapter.offer());
    assert!(host.advertisement().capabilities.iter().any(|offer| {
        offer.implementation.implementation_id.as_str() == LOCAL_MODEL_REPLY_EVENTS_IMPLEMENTATION
    }));
    assert!(!host.advertisement().capabilities.iter().any(|offer| {
        offer.implementation.implementation_id.as_str() == conduit_ai::LOCAL_MODEL_IMPLEMENTATION
    }));
    reply_play::verify(&mut host);
}
