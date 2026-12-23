//! Exercise selection and PCM dispatch on one checked IMAGE and Boot.
use super::*;
use conduit_host_make::{
    build_default_host_image, check_host_configuration, parse_host_configuration_conduit,
    BuildInputs,
};

#[test]
fn selected_image_streams_only_with_current_microphone_authority() {
    let _process = microphone_process();
    let (root, executable) = fixture(
        r#"#!/bin/sh
if [ "$1" = "--capture" ]; then shift; fi
if [ "$1" = "-l" ]; then
  echo 'card 999: ConduitFixture [Fixture], device 0: Capture [Capture]'
  exit 0
fi
echo capture >> "$0.capture"
dd if="$0.pcm" bs=1280 count=1 status=none
while [ ! -f "$0.go" ]; do sleep .01; done
dd if="$0.pcm" bs=1280 skip=1 status=none
"#,
        "checked-image",
    );
    let discovery = AlsaMicrophoneDiscovery::inspect(&executable).unwrap();
    let base = &discovery.observations[0].base_identity;
    let endpoint = format!("std/audio/alsa-input/{base}/card-ConduitFixture/device-0");
    let source = include_str!("../../profiles/linux-computer.host.conduit")
        .replace("clock/monotonic", "timer/monotonic")
        .replace("  limits =", &format!(r#"  base = {{kind: "audio/microphone", implementation: "std/alsa-microphone-clip@1", initialization: {{executable: "{}", executable_sha256: "{}", card_id: "ConduitFixture", base_identity: "{base}", device: 0, capture_milliseconds: 801, timeout_milliseconds: 2000}}}}
  capability = {{kind: "media/capture-microphone-pcm", pinned_implementation: "std/alsa-microphone-pcm@1"}}
  capability = {{kind: "speech/window-to-clip", pinned_implementation: "std/speech-window-to-clip@1"}}
  capability = {{kind: "time/tick", pinned_implementation: "std/kernel-time-tick@2"}}
  capability = {{kind: "text/literal", pinned_implementation: "std/kernel-text-literal@1"}}
  need = {{id: "timer/main", class: "conduit.resource/timer-slot@1", slots: 1, bytes: 512}}
  need = {{id: "{endpoint}", class: "conduit.resource/audio-capture-alsa-hw@1", slots: 1, bytes: 96000}}
  limits ="#, executable.display(), discovery.executable_sha256.trim_start_matches("sha256:")));
    let catalog = conduit_workspace_make::catalog();
    let packages = conduit_workspace_make::package_set();
    let checked = check_host_configuration(
        parse_host_configuration_conduit(&source).unwrap(),
        &catalog,
        &packages,
    )
    .unwrap();
    let (image, _) = build_default_host_image(
        checked.profile().clone(),
        &catalog,
        &packages,
        &BuildInputs {
            source_identity: "fixture/finite-pcm-image".into(),
            toolchain_available: true,
        },
    )
    .unwrap();
    let host = StdHost::from_selected_timer_and_finite_microphone_image(
        StdHostConfig {
            host_id: "fixture/selected-pcm".into(),
            boot_id: "boot/selected-pcm".into(),
            offer_generation: OfferGeneration(1),
        },
        &image,
        &catalog,
        &checked,
        None,
    )
    .unwrap();
    assert!(!root.join("arecord.capture").exists());
    run_window(host, root, Some(&endpoint));
}
