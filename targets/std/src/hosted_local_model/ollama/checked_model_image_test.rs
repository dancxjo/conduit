//! Configure the reviewed generation Back with its actual five provider pools.
use super::*;
use crate::hosted_local_model::{HostedLocalModelAdapter, OllamaLocalModelAdapter};
use crate::image_initialization::model_proof_configuration::{
    add_ollama, add_ryan_with_reply_events,
};
use conduit_host_make::*;

pub(super) fn host(
    config: StdHostConfig,
    adapter: &OllamaLocalModelAdapter,
    model: &str,
    voice: bool,
) -> StdHost {
    let mut source = parse_host_configuration_conduit(
        &include_str!("../../../profiles/linux-computer.host.conduit")
            .replace("clock/monotonic", "timer/monotonic"),
    )
    .unwrap();
    source.limits.heap_arena_bytes = 512 * 1024 * 1024;
    source.capabilities.push(CapabilityIntent {
        kind: "time/tick".into(),
        pinned_implementation: Some(conduit_std_offers::TICK_IMPLEMENTATION.into()),
    });
    source.resources.push(ResourceBudget {
        id: "timer/main".into(),
        class: conduit_core::TIMER_RESOURCE_CLASS.into(),
        slots: 1,
        bytes: 512,
    });
    add_ollama(&mut source, adapter, model);
    if voice {
        source.limits.heap_arena_bytes = 1536 * 1024 * 1024;
        source.limits.evidence_items = 32768;
        add_ryan_with_reply_events(&mut source, true);
    }
    let catalog = conduit_workspace_make::catalog();
    let packages = conduit_workspace_make::package_set();
    let checked = check_host_configuration(source, &catalog, &packages).unwrap();
    if let Some(output) = std::env::var_os("PETE_CHECKED_MODEL_HOST_SOURCE") {
        use std::io::Write;
        let canonical = canonical_host_configuration_conduit(checked.configuration()).unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(output)
            .unwrap()
            .write_all(canonical.as_bytes())
            .unwrap();
    }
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

pub(super) fn render_voice(host: &mut StdHost, scope: PreparedBodyFragment<'_>) {
    let memory = host.kernel_resources.image_memory_observer();
    let baseline = memory.load(Ordering::Acquire);
    let play = host.prepare_funded_remote_fragment(scope).unwrap();
    assert!(memory.load(Ordering::Acquire) - baseline > 768 * 1024 * 1024);
    println!(
        "ordinary checked voice Play={}",
        play.identity().active_play_id.as_str()
    );
    thinking_voice::render(host, play, true);
    assert_eq!(memory.load(Ordering::Acquire), baseline);
    assert!(host.kernel_resources.is_idle());
}
