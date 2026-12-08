//! Configure the reviewed generation Back with its actual five provider pools.
use super::*;
use crate::hosted_local_model::{HostedLocalModelAdapter, OllamaLocalModelAdapter};
use conduit_host_hosted::ollama_initialization::{
    OLLAMA_BASE_KIND, OLLAMA_PROVIDER_IMPLEMENTATION,
};
use conduit_host_make::*;
use sha2::{Digest, Sha256};

pub(super) fn host(
    config: StdHostConfig,
    adapter: &OllamaLocalModelAdapter,
    model: &str,
) -> StdHost {
    let digest = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(adapter.offer()).unwrap())
    );
    let mut source = parse_host_configuration_conduit(
        &include_str!("../../../profiles/linux-computer.host.conduit")
            .replace("clock/monotonic", "timer/monotonic"),
    )
    .unwrap();
    source.limits.heap_arena_bytes = 512 * 1024 * 1024;
    source.bases.push(ConfigurationBase {
        kind: OLLAMA_BASE_KIND.into(),
        implementation: Some(OLLAMA_PROVIDER_IMPLEMENTATION.into()),
        implementations: vec![],
        initialization: Some(
            serde_json::from_value(serde_json::json!({
                "endpoint": DEFAULT_OLLAMA_ENDPOINT,
                "model": model,
                "model_memory_mib": adapter.offer().limits.admitted_memory_mib,
                "offer_sha256": digest,
            }))
            .unwrap(),
        ),
    });
    for offer in adapter
        .offer()
        .capability_offers()
        .unwrap()
        .into_iter()
        .chain([
            conduit_std_offers::tick_capability_offer(),
            conduit_std_offers::model_result_flow_to_text_std_offer(),
        ])
    {
        source.capabilities.push(CapabilityIntent {
            kind: offer.kind_id.as_str().into(),
            pinned_implementation: Some(offer.implementation.implementation_id.as_str().into()),
        });
    }
    source.resources.push(ResourceBudget {
        id: "timer/main".into(),
        class: conduit_core::TIMER_RESOURCE_CLASS.into(),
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
            source_identity: "fixture/checked-ollama".into(),
            toolchain_available: true,
        },
    )
    .unwrap();
    let host = StdHost::from_selected_model_image(config, &image, &catalog, &checked).unwrap();
    assert_eq!(host.local_model.as_ref().unwrap().offer(), adapter.offer());
    println!(
        "installed generation checked IMAGE={}",
        image.manifest.image_id
    );
    host
}
