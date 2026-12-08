//! Construct the checked Host from reviewed replay or deterministic input.
use super::*;
use sha2::{Digest, Sha256};
use std::{fs, os::unix::fs::PermissionsExt, path::Path};

fn save_executable(path: &Path, script: &str) {
    fs::write(path, script).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

pub(super) fn audio_host(
    root: &Path,
    reviewed: Option<&ReviewedWhisper>,
    configure: impl FnOnce(&mut HostConfiguration),
) -> (
    StdHost,
    Option<crate::hosted_audio::HostedPlaybackSelection>,
) {
    use crate::hosted_speech_recognition::{WhisperDiscovery, WhisperLimits};
    let microphone = root.join("arecord");
    let coverage_file = root.join("coverage.native");
    let silence = "\\000\\000".repeat(320);
    let payload = if let Some(reviewed) = reviewed {
        let save_clip = |name, source: &Path| {
            let mut pcm = fs::read(source).unwrap();
            assert!(!pcm.is_empty() && pcm.len() % 2 == 0);
            pcm.resize(pcm.len().next_multiple_of(640), 0);
            let path = root.join(name);
            fs::write(&path, pcm).unwrap();
            path
        };
        let path = save_clip("speech.pcm", &reviewed.pcm);
        let mut payload = format!(
            "for i in 1 2 3 4 5 6 7 8 9 10; do printf '{silence}'; done\n/bin/cat {path:?}\n"
        );
        if let Some(second) = &reviewed.second_pcm {
            let next = save_clip("speech-second.pcm", second);
            let trigger = root.join("second-turn");
            payload.push_str(&format!(
                "while [ ! -f {trigger:?} ]; do printf '{silence}'; done\n/bin/cat {next:?}\n"
            ));
        }
        payload.push_str(&format!("while :; do printf '{silence}'; done"));
        payload
    } else {
        let speech = "\\020\\020".repeat(320);
        format!(
            r#"i=0
while :; do
    if [ "$i" -ge 20 ] && [ "$i" -lt 35 ]; then printf '{speech}'; else printf '{silence}'; fi
    i=$((i+1))
done"#
        )
    };
    let script = format!(
        r#"#!/bin/sh
set -e
if [ "$2" = "-l" ]; then
    printf '%s\n' 'card 65535: PeteFixture [Pete fixture], device 7: Fixture [Fixture]'
    exit 0
fi
{payload}
"#
    );
    save_executable(&microphone, &script);
    let (whisper, model) = if let Some(reviewed) = reviewed {
        (reviewed.executable.clone(), reviewed.model.clone())
    } else {
        let whisper = root.join("whisper");
        let model = root.join("model.bin");
        save_executable(
            &whisper,
            r#"#!/bin/sh
while [ $# -gt 0 ]; do
    if [ "$1" = --output-file ]; then out=$2; shift 2; else shift; fi
done
printf 'Pete, hello\n' > "${out}.txt"
"#,
        );
        fs::write(&model, b"synthetic review model").unwrap();
        (whisper, model)
    };
    let discovery = WhisperDiscovery::inspect(&whisper, &model).unwrap();
    let coverage = crate::hosted_language::tests::fixture_coverage(
        &discovery.provider_identity(),
        "en",
        "language/english",
    );
    fs::write(&coverage_file, coverage.clone().encode().unwrap()).unwrap();
    let limits = WhisperLimits::clip_recognition(1, Duration::from_secs(20));
    let (recognition, _) = super::super::checked_recognizer_fixture::build(
        &whisper,
        &model,
        &coverage_file,
        &discovery,
        limits,
        768 * 1024 * 1024,
    );
    let mut source = recognition.configuration().clone();
    source.limits.heap_arena_bytes = 1024 * 1024 * 1024;
    source.bases.push(ConfigurationBase {
        kind: BASE_KIND.into(),
        implementation: Some(CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION.into()),
        implementations: vec![],
        initialization: Some(
            serde_json::from_value(serde_json::json!({
                "executable": microphone,
                "executable_sha256": format!("{:x}", Sha256::digest(script.as_bytes())),
                "card_id": "PeteFixture",
                "base_identity": "alsa-card-65535",
                "device": 7,
                "capture_milliseconds": 1000,
                "timeout_milliseconds": 3000,
            }))
            .unwrap(),
        ),
    });
    for offer in [
        conduit_std_offers::standing_microphone_pcm_offer(),
        conduit_std_offers::speech_endpoint_offer(),
    ] {
        source.capabilities.push(CapabilityIntent {
            kind: offer.kind_id.as_str().into(),
            pinned_implementation: Some(offer.implementation.implementation_id.as_str().into()),
        });
    }
    source.resources.push(ResourceBudget {
        id: "std/audio/alsa-input/alsa-card-65535/card-PeteFixture/device-7".into(),
        class: MICROPHONE_CAPTURE_RESOURCE_CLASS.into(),
        slots: 1,
        bytes: 32000,
    });
    let config = StdHostConfig {
        host_id: "host/speech".into(),
        boot_id: "boot/speech".into(),
        offer_generation: OfferGeneration(1),
    };
    let speaker = reviewed
        .and_then(|reviewed| reviewed.second_pcm.as_ref())
        .map(|_| prepare_speaker(&config, &mut source));
    configure(&mut source);
    let catalog = conduit_workspace_make::catalog();
    let packages = conduit_workspace_make::package_set();
    let checked = check_host_configuration(source, &catalog, &packages).unwrap();
    let (image, _) = build_default_host_image(
        checked.profile().clone(),
        &catalog,
        &packages,
        &BuildInputs {
            source_identity: "fixture/checked-speech-input".into(),
            toolchain_available: true,
        },
    )
    .unwrap();
    let recognizer = discovery
        .declare_language_coverage(coverage)
        .unwrap()
        .initialize(limits)
        .unwrap();
    let host = StdHost::from_selected_speech_input_image(
        config,
        &image,
        &catalog,
        &checked,
        Some(recognizer),
        speaker.as_ref(),
    )
    .unwrap();
    (host, speaker)
}

fn prepare_speaker(
    config: &StdHostConfig,
    source: &mut HostConfiguration,
) -> crate::hosted_audio::HostedPlaybackSelection {
    use crate::hosted_audio::{
        AlsaPlaybackObservation, FakePlaybackBehavior, HostedPlaybackSelection,
    };
    let selected = HostedPlaybackSelection::deterministic_fake(
        AlsaPlaybackObservation {
            card_index: 65534,
            card_id: "PeteSpeaker".into(),
            card_name: "Pete reply digest fixture".into(),
            device: 0,
            device_name: "PCM".into(),
            base_identity: "alsa-card-65534".into(),
        },
        config.boot_id.clone(),
        config.offer_generation,
        FakePlaybackBehavior::Success,
    )
    .with_executable_sha256("ab".repeat(32))
    .unwrap();
    source.bases.push(ConfigurationBase {
        kind: "audio/speaker".into(),
        implementation: Some(conduit_std_offers::AUDIO_PLAY_ALSA_HW_IMPLEMENTATION.into()),
        implementations: vec![],
        initialization: Some(
            serde_json::from_value(serde_json::json!({
                "executable_sha256": "ab".repeat(32),
                "card_id": "PeteSpeaker",
                "device": 0,
                "base_identity": "alsa-card-65534",
            }))
            .unwrap(),
        ),
    });
    for offer in [
        conduit_std_offers::audio_convert_pcm_flow_offer(),
        conduit_std_offers::audio_continuous_play_alsa_offer(),
    ] {
        source.capabilities.push(CapabilityIntent {
            kind: offer.kind_id.as_str().into(),
            pinned_implementation: Some(offer.implementation.implementation_id.as_str().into()),
        });
    }
    source.resources.push(ResourceBudget {
        id: selected.pool_id().as_str().into(),
        class: conduit_std_offers::AUDIO_PLAYBACK_RESOURCE_CLASS.into(),
        slots: 1,
        bytes: 1,
    });
    selected
}
