use super::*;
use conduit_host_make::{
    build_default_host_image, check_host_configuration, parse_host_configuration_conduit,
    BuildInputs, CapabilityIntent, ConfigurationBase, ResourceBudget,
};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    time::{SystemTime, UNIX_EPOCH},
};

#[test]
fn checked_ryan_boot_binds_provider_and_refuses_drift_without_speaking() {
    let root = std::env::temp_dir().join(format!(
        "conduit-initial-ryan-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
    ));
    fs::create_dir(&root).unwrap();
    let python = root.join("python");
    let runtime = root.join("runtime");
    let marker = root.join("started");
    fs::create_dir(&runtime).unwrap();
    fs::write(
        &python,
        format!("#!/bin/sh\ntouch '{}'\nexit 99\n", marker.display()),
    )
    .unwrap();
    fs::set_permissions(&python, fs::Permissions::from_mode(0o700)).unwrap();
    let model = runtime.join("en_US-ryan-medium.onnx");
    fs::write(&model, b"fixture model").unwrap();
    fs::write(
        runtime.join("en_US-ryan-medium.onnx.json"),
        br#"{"audio":{"sample_rate":22050}}"#,
    )
    .unwrap();
    let discovery = EspeakDiscovery::inspect_ryan(&python, &runtime).unwrap();
    let mut configuration = parse_host_configuration_conduit(
        &include_str!("../../../profiles/linux-computer.host.conduit")
            .replace("clock/monotonic", "timer/monotonic"),
    )
    .unwrap();
    configuration.bases.push(ConfigurationBase {
        kind: BASE_KIND.into(),
        implementation: Some(conduit_std_offers::RYAN_REPLY_STREAM_IMPLEMENTATION.into()),
        implementations: Vec::new(),
        initialization: Some(
            serde_json::from_value(serde_json::json!({
                "python": python,
                "runtime": runtime,
                "provider_sha256": discovery.provider_sha256,
            }))
            .unwrap(),
        ),
    });
    for (kind, implementation) in [
        ("time/tick", conduit_std_offers::TICK_IMPLEMENTATION),
        (
            conduit_tongues::SPEECH_SYNTHESIZE_REPLY_EVENTS_KIND,
            conduit_std_offers::RYAN_REPLY_STREAM_IMPLEMENTATION,
        ),
    ] {
        configuration.capabilities.push(CapabilityIntent {
            kind: kind.into(),
            pinned_implementation: Some(implementation.into()),
        });
    }
    let pool_id = format!("std/ryan-onnx/{}", discovery.provider_sha256);
    configuration.resources.extend([
        ResourceBudget {
            id: "timer/main".into(),
            class: TIMER_RESOURCE_CLASS.into(),
            slots: 1,
            bytes: 512,
        },
        ResourceBudget {
            id: pool_id.clone(),
            class: conduit_std_offers::RYAN_PROVIDER_RESOURCE_CLASS.into(),
            slots: 1,
            bytes: 1024 * 1024,
        },
    ]);
    let catalog = conduit_workspace_make::catalog();
    let packages = conduit_workspace_make::package_set();
    let checked = check_host_configuration(configuration, &catalog, &packages).unwrap();
    let image = build_default_host_image(
        checked.profile().clone(),
        &catalog,
        &packages,
        &BuildInputs {
            source_identity: "fixture/initial-ryan".into(),
            toolchain_available: true,
        },
    )
    .unwrap()
    .0;
    let config = StdHostConfig {
        host_id: "host/ryan".into(),
        boot_id: "boot/ryan".into(),
        offer_generation: OfferGeneration(1),
    };
    let host = StdHost::from_selected_timer_and_audio_image(
        config.clone(),
        &image,
        &catalog,
        &checked,
        None,
    )
    .unwrap();
    let adapter = host.speech_synthesis.as_ref().unwrap();
    assert_eq!(adapter.resource_offer().pool_id.as_str(), pool_id);
    assert!(host
        .advertisement()
        .resources
        .contains(&adapter.resource_offer()));
    assert!(host
        .advertisement()
        .capabilities
        .contains(&adapter.reply_streaming_offer().unwrap()));
    assert!(host.playback.is_none());
    assert!(host.microphone.is_none());
    assert!(!marker.exists());
    drop(host);

    fs::write(&model, b"different fixture model").unwrap();
    let refusal =
        StdHost::from_selected_timer_and_audio_image(config, &image, &catalog, &checked, None)
            .err()
            .expect("changed provider must refuse a checked Boot");
    assert!(
        refusal.contains("differs from the checked closure"),
        "{refusal}"
    );
    assert!(!marker.exists());
    fs::remove_dir_all(root).unwrap();
}
