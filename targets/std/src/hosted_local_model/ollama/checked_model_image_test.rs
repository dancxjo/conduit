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
    voice: bool,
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
    if voice {
        add_ryan(&mut source);
    }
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

#[test]
#[ignore = "requires the reviewed local Ollama model"]
fn installed_image_runs_reviewed_ollama_generation() {
    exercise_thinking(ThinkingOutput::CheckedModel);
}

#[test]
#[ignore = "requires reviewed local Ollama and Ryan assets"]
fn installed_image_renders_reviewed_ollama_replies_with_ryan() {
    exercise_thinking(ThinkingOutput::CheckedVoice);
}

fn add_ryan(source: &mut HostConfiguration) {
    use conduit_host_hosted::ryan_initialization::{
        RYAN_BASE_KIND, RYAN_CONTENT_BYTES, RYAN_PROVIDER_IMPLEMENTATION, RYAN_PROVIDER_POOL,
    };
    use std::{fs, path::PathBuf};
    #[derive(serde::Deserialize)]
    struct Assets {
        checkpoint: PathBuf,
        config: PathBuf,
        pronunciation_library: PathBuf,
        runtime_library: String,
    }
    let assets: Assets = serde_json::from_slice(
        &fs::read(std::env::var_os("CONDUIT_RYAN_PROOF_ASSETS").unwrap()).unwrap(),
    )
    .unwrap();
    let worker = PathBuf::from(std::env::var_os("CONDUIT_RYAN_PROOF_WORKER").unwrap());
    let mut identity = Sha256::new();
    for path in [
        worker.as_path(),
        assets.pronunciation_library.as_path(),
        std::path::Path::new(&assets.runtime_library),
        assets.checkpoint.as_path(),
        assets.config.as_path(),
    ] {
        identity.update(Sha256::digest(fs::read(path).unwrap()));
    }
    identity.update(8u16.to_le_bytes());
    source.limits.heap_arena_bytes = 1536 * 1024 * 1024;
    source.limits.evidence_items = 32768;
    source.bases.push(ConfigurationBase {
        kind: RYAN_BASE_KIND.into(),
        implementation: Some(RYAN_PROVIDER_IMPLEMENTATION.into()),
        implementations: vec![],
        initialization: Some(
            serde_json::from_value(serde_json::json!({
                "worker": worker,
                "pronunciation_library": assets.pronunciation_library,
                "config": assets.config,
                "checkpoint": assets.checkpoint,
                "runtime_library": assets.runtime_library,
                "content_sha256": format!("{:x}", identity.finalize()),
                "maximum_calls": 8,
            }))
            .unwrap(),
        ),
    });
    source.resources.push(ResourceBudget {
        id: RYAN_PROVIDER_POOL.into(),
        class: conduit_std_offers::RYAN_RESOURCE_CLASS.into(),
        slots: 1,
        bytes: RYAN_CONTENT_BYTES,
    });
    let commit = conduit_std_offers::generated_reply_commit_offer();
    for (kind, implementation) in [
        (
            conduit_std_offers::ryan_streaming_kind().kind_id,
            conduit_std_offers::RYAN_STREAM_IMPLEMENTATION.to_owned(),
        ),
        (
            commit.kind_id,
            commit.implementation.implementation_id.as_str().to_owned(),
        ),
    ] {
        source.capabilities.push(CapabilityIntent {
            kind: kind.as_str().into(),
            pinned_implementation: Some(implementation),
        });
    }
}

pub(super) fn render_voice(host: &mut StdHost, scope: PreparedBodyFragment<'_>) {
    let memory = host.kernel_resources.image_memory_observer();
    let baseline = memory.load(Ordering::Acquire);
    let play = host.prepare_funded_remote_fragment(scope).unwrap();
    assert!(memory.load(Ordering::Acquire) - baseline > 768 * 1024 * 1024);
    println!(
        "ordinary checked voice Play={}",
        play.identity().active_play_id.as_str()
    );
    thinking_voice::render(host, play);
    assert_eq!(memory.load(Ordering::Acquire), baseline);
    assert!(host.kernel_resources.is_idle());
}
