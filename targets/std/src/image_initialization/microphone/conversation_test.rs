//! Checked startup and one causal capture-to-recognition Body Play.
use super::*;
use conduit_body::{
    Body, BodyPlan, BodyPlayIdentity, BodyPlotPlan, BodyWorkset, PreparedBodyFragment, ResidentPlot,
};
use conduit_host_make::*;
use conduit_kernel::scheduler::RemoteIngressOutcome;
use conduit_planner::{
    default_expanded_placements, plan_expanded_authoring_with_connection_limits,
    ConnectionQueueLimits, ForeBoundaryKey, PlanningOptions,
};
use conduit_plot::rust_binding::NativeRustBinding;
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ProfileCatalog, StartupCatalog,
};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    time::Instant,
};

#[test]
fn checked_audio_body_delivers_capture_to_committed_whisper_turn() {
    check_committed_turn(None, "Pete, hello");
}

struct ReviewedWhisper {
    executable: PathBuf,
    model: PathBuf,
    pcm: PathBuf,
}

#[test]
#[ignore = "requires reviewed Whisper and prerecorded speech PCM"]
fn checked_audio_body_recognizes_reviewed_pete_speech() {
    let path = |key| PathBuf::from(std::env::var_os(key).expect(key));
    let clips = path("PETE_REAL_WHISPER_CLIPS");
    check_committed_turn(
        Some(ReviewedWhisper {
            executable: path("PETE_REAL_WHISPER_EXECUTABLE"),
            model: path("PETE_REAL_WHISPER_MODEL"),
            pcm: clips.join("addressed-c.pcm"),
        }),
        "Pete, what did I just ask you?",
    );
    check_committed_turn(
        Some(ReviewedWhisper {
            executable: path("PETE_REAL_WHISPER_EXECUTABLE"),
            model: path("PETE_REAL_WHISPER_MODEL"),
            pcm: clips.join("addressed-d.pcm"),
        }),
        "Pete, tell me your name.",
    );
}

#[cfg(all(feature = "native-model-backing", target_env = "gnu"))]
#[test]
#[ignore = "requires reviewed Whisper, Ollama and Ryan assets"]
fn checked_audio_body_recognizes_with_models_on_the_same_image() {
    use crate::hosted_local_model::{OllamaDiscovery, DEFAULT_OLLAMA_ENDPOINT};
    use crate::image_initialization::model_proof_configuration::{add_ollama, add_ryan};
    let path = |key| PathBuf::from(std::env::var_os(key).expect(key));
    let name = std::env::var("PETE_OLLAMA_TEST_MODEL").unwrap();
    let adapter = OllamaDiscovery::discover_at(DEFAULT_OLLAMA_ENDPOINT, &name)
        .unwrap()
        .initialize(4096, vec![conduit_ai::LocalModelKindProfile::GenerateFlow])
        .unwrap();
    check_turn_with_image(
        Some(ReviewedWhisper {
            executable: path("PETE_REAL_WHISPER_EXECUTABLE"),
            model: path("PETE_REAL_WHISPER_MODEL"),
            pcm: path("PETE_REAL_WHISPER_CLIPS").join("addressed-d.pcm"),
        }),
        "Pete, tell me your name.",
        |source| {
            source.limits.heap_arena_bytes = 1536 * 1024 * 1024;
            source.limits.evidence_items = 32768;
            add_ollama(source, &adapter, &name);
            add_ryan(source);
        },
    );
}

fn check_committed_turn(reviewed: Option<ReviewedWhisper>, expected: &str) {
    check_turn_with_image(reviewed, expected, |_| {});
}

fn check_turn_with_image(
    reviewed: Option<ReviewedWhisper>,
    expected: &str,
    configure: impl FnOnce(&mut HostConfiguration),
) {
    let root = tempfile::tempdir().unwrap();
    let mut host = audio_host(root.path(), reviewed.as_ref(), configure);
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    conduit_semantic_catalog::install_text_pipeline_catalogs(&mut startup, &mut profiles).unwrap();
    conduit_semantic_catalog::install_microphone_clip_catalogs(&mut startup, &mut profiles)
        .unwrap();
    conduit_tongues::install_speech_recognition_catalog(&mut startup, &mut profiles).unwrap();
    let source = r#"plot checked-utterance (
        >> request: Text
        turns: CommittedClipTurn...| >>
    ) {
        capture: media/listen-microphone-pcm
        endpoint: speech/endpoint-windows
        recognize: speech/recognize-committed-clips(language-request = {language: "language/english", variety: none(empty), variety_policy: language_sufficient(empty)})
        request >> capture.request
        capture.pcm >> endpoint.frames
        endpoint.clip >> recognize.clip
        recognize.turns >> turns
    }"#;
    let document = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let expanded =
        expand_canonical_plot_for_authoring(&document, "checked-utterance", &profiles).unwrap();
    let hosts = [host.advertisement().clone()];
    let placements = default_expanded_placements(&expanded.expanded, &hosts).unwrap();
    let track = ConnectionTrack::Payload;
    let boundaries = BTreeMap::from(
        [
            (PortDirection::Input, "request", 16),
            (
                PortDirection::Output,
                "turns",
                conduit_tongues::MAXIMUM_COMMITTED_CLIP_TURN_BYTES,
            ),
        ]
        .map(|(direction, port, byte_capacity)| {
            (
                ForeBoundaryKey {
                    direction,
                    front_port_id: port_id(port),
                    track,
                },
                ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity,
                },
            )
        }),
    );
    let offer_limit = |gear| {
        let placement = &placements.by_gear[gear];
        hosts[0]
            .capabilities
            .iter()
            .find(|offer| offer.capability_id == placement.capability_id)
            .unwrap()
            .limits
            .max_queue_bytes
    };
    let connection_limits = expanded
        .expanded
        .connections
        .iter()
        .map(|cord| {
            let byte_capacity = match cord.source_port_id.as_str() {
                "pcm" => conduit_std_offers::MICROPHONE_PCM_BLOCK_BYTES,
                "clip" => conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32,
                other => panic!("unexpected internal audio port {other}"),
            };
            (
                (
                    cord.source_gear_id.clone(),
                    cord.source_port_id.clone(),
                    cord.sink_gear_id.clone(),
                    cord.sink_port_id.clone(),
                ),
                ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: byte_capacity
                        .min(offer_limit(&cord.source_gear_id))
                        .min(offer_limit(&cord.sink_gear_id)),
                },
            )
        })
        .collect();
    let plan = plan_expanded_authoring_with_connection_limits(
        &expanded,
        &hosts,
        &placements,
        &["conduit.base/local@1".into()],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32,
            authority_grants: &[host
                .standing_microphone_authority_grant("grant/fixture-standing")
                .unwrap()],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &connection_limits,
        &boundaries,
    )
    .unwrap();
    let plot = ResidentPlot::new(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
    );
    let body = Body::born_with_plots(
        BodyWorkset::from_plots([plot.clone()]).unwrap(),
        1,
        "speech/born".into(),
    )
    .unwrap();
    let wake = body.wake(1, "speech/wake".into()).unwrap().1;
    let plan = BodyPlan::seal(&wake, vec![BodyPlotPlan { plot, plan }]).unwrap();
    let identity = BodyPlayIdentity::bind(&plan, 1);
    let scope =
        PreparedBodyFragment::prepare_for_host(&wake, &plan, &identity, host.advertisement())
            .unwrap();
    let meter = host.kernel_resources.image_memory_observer();
    let baseline = meter.load(Ordering::Acquire);
    let mut play = host.prepare_funded_remote_fragment(scope).unwrap();
    assert_eq!(
        play.runtime_mut()
            .admit_external_fore("request", track, 0, b"capture")
            .unwrap(),
        RemoteIngressOutcome::Accepted { sequence: 0 }
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    let turn = loop {
        play.step().unwrap();
        if let Some(request) = play.next_host_request() {
            assert!(
                host.complete_remote_microphone_host_call(&mut play, request, || false)
                    .unwrap()
                    || play
                        .runtime_mut()
                        .begin_whisper_window(request, host.speech_recognition.as_mut(), || false)
                        .unwrap()
            );
        }
        play.runtime_mut().poll_microphone_pcm(false).unwrap();
        play.runtime_mut()
            .poll_whisper_window(host.speech_recognition.as_mut())
            .unwrap();
        if let Some(result) = play
            .runtime_mut()
            .take_external_fore("turns", track)
            .unwrap()
        {
            break conduit_tongues::CommittedClipTurn::decode(&result.bytes).unwrap();
        }
        assert!(
            Instant::now() < deadline,
            "checked speech-input Play did not emit a turn"
        );
        std::thread::sleep(Duration::from_millis(2));
    };
    assert_eq!(turn.message().text, expected);
    host.release_remote_fragment(play).unwrap();
    assert_eq!(meter.load(Ordering::Acquire), baseline);
    assert!(host.kernel_resources.is_idle());
    println!(
        "ordinary checked capture, endpoint and Whisper committed {:?}",
        turn.message().text
    );
}

fn save_executable(path: &Path, script: &str) {
    fs::write(path, script).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

fn audio_host(
    root: &Path,
    reviewed: Option<&ReviewedWhisper>,
    configure: impl FnOnce(&mut HostConfiguration),
) -> StdHost {
    use crate::hosted_speech_recognition::{WhisperDiscovery, WhisperLimits};
    let microphone = root.join("arecord");
    let coverage_file = root.join("coverage.native");
    let silence = "\\000\\000".repeat(320);
    let payload = if let Some(reviewed) = reviewed {
        let mut pcm = fs::read(&reviewed.pcm).unwrap();
        assert!(!pcm.is_empty() && pcm.len() % 2 == 0);
        pcm.resize(pcm.len().next_multiple_of(640), 0);
        let path = root.join("speech.pcm");
        fs::write(&path, pcm).unwrap();
        format!("for i in 1 2 3 4 5 6 7 8 9 10; do printf '{silence}'; done\n/bin/cat {path:?}\nwhile :; do printf '{silence}'; done")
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
    StdHost::from_selected_speech_input_image(
        StdHostConfig {
            host_id: "host/speech".into(),
            boot_id: "boot/speech".into(),
            offer_generation: OfferGeneration(1),
        },
        &image,
        &catalog,
        &checked,
        Some(recognizer),
        None,
    )
    .unwrap()
}
