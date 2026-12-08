//! Checked startup and causal speech through an ordinary Body Play.
#[path = "conversation_host_fixture.rs"]
mod host_fixture;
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
use host_fixture::audio_host;
#[path = "conversation_reply_fixture.rs"]
mod reply_fixture;
use std::{collections::BTreeMap, path::PathBuf, sync::atomic::Ordering, time::Instant};

#[test]
fn checked_audio_body_delivers_capture_to_committed_whisper_turn() {
    check_committed_turn(None, "Pete, hello");
}

struct ReviewedWhisper {
    executable: PathBuf,
    model: PathBuf,
    pcm: PathBuf,
    second_pcm: Option<PathBuf>,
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
            second_pcm: None,
        }),
        "Pete, what did I just ask you?",
    );
    check_committed_turn(
        Some(ReviewedWhisper {
            executable: path("PETE_REAL_WHISPER_EXECUTABLE"),
            model: path("PETE_REAL_WHISPER_MODEL"),
            pcm: clips.join("addressed-d.pcm"),
            second_pcm: None,
        }),
        "Pete, tell me your name.",
    );
}

#[cfg(all(
    feature = "playback-fixture",
    feature = "native-model-backing",
    target_env = "gnu"
))]
#[test]
#[ignore = "requires reviewed Whisper, Ollama and Ryan assets"]
fn checked_audio_body_answers_a_whisper_turn_through_ryan() {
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
            second_pcm: Some(path("PETE_REAL_WHISPER_CLIPS").join("addressed-c.pcm")),
        }),
        "Pete, tell me your name.",
        true,
        |source| {
            source.limits.heap_arena_bytes = 1536 * 1024 * 1024;
            source.limits.evidence_items = 32768;
            add_ollama(source, &adapter, &name);
            add_ryan(source);
            let offer = conduit_std_offers::body_chat_prompt_std_offer();
            source.capabilities.push(CapabilityIntent {
                kind: offer.kind_id.as_str().into(),
                pinned_implementation: Some(offer.implementation.implementation_id.as_str().into()),
            });
        },
    );
}

fn check_committed_turn(reviewed: Option<ReviewedWhisper>, expected: &str) {
    check_turn_with_image(reviewed, expected, false, |_| {});
}

fn check_turn_with_image(
    reviewed: Option<ReviewedWhisper>,
    expected: &str,
    spoken: bool,
    configure: impl FnOnce(&mut HostConfiguration),
) {
    let root = tempfile::tempdir().unwrap();
    let (mut host, speaker) = audio_host(root.path(), reviewed.as_ref(), configure);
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
    let replay_source;
    let source = if spoken {
        conduit_ai::install_llm_semantic_catalog(&mut startup, &mut profiles).unwrap();
        conduit_ai::install_model_text_catalog(&mut startup, &mut profiles).unwrap();
        conduit_tongues::install_speech_synthesis_catalog(&mut startup, &mut profiles).unwrap();
        conduit_tongues::install_speech_commit_catalog(&mut startup, &mut profiles).unwrap();
        conduit_semantic_catalog::install_sound_catalogs(&mut startup, &mut profiles).unwrap();
        conduit_chat::install_body_chat_catalog(&mut startup, &mut profiles).unwrap();
        replay_source = include_str!("../../../../../plots/pete-conversation/main.conduit")
            .replace(
                "plot pete-conversation {",
                "plot checked-utterance (
        >> request: Text
        >> body-context: $BodyConversationContext
        audio: audio/pcm-frames@1...| >>
        turns: CommittedClipTurn...| >>
        reply: Text...| >>
    ) {",
            )
            .lines()
            .filter(|line| {
                !["context:"]
                    .iter()
                    .any(|prefix| line.trim_start().starts_with(prefix))
            })
            .collect::<Vec<_>>()
            .join("\n")
            .replace(
                "\"capture\" >> capture.request",
                "request >> capture.request",
            )
            .replace(
                "context.context >> prompt.context",
                "body-context >> prompt.context",
            )
            .replace(
                "voice.audio >> convert.audio",
                "voice.audio >> convert.audio
    voice.audio >> audio",
            )
            .replace(
                "recognize.turns >> speech-text.message",
                "recognize.turns >> speech-text.message
    recognize.turns >> turns",
            )
            .replace(
                "reply-text.text >> commit.generated",
                "reply-text.text >> commit.generated
    reply-text.text >> reply",
            );
        replay_source.as_str()
    } else {
        source
    };
    let document = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let expanded =
        expand_canonical_plot_for_authoring(&document, "checked-utterance", &profiles).unwrap();
    let hosts = [host.advertisement().clone()];
    let placements = default_expanded_placements(&expanded.expanded, &hosts).unwrap();
    let track = ConnectionTrack::Payload;
    let mut fore = vec![
        (PortDirection::Input, "request", 16),
        (
            PortDirection::Output,
            "turns",
            conduit_tongues::MAXIMUM_COMMITTED_CLIP_TURN_BYTES,
        ),
    ];
    if spoken {
        fore.extend([
            (
                PortDirection::Input,
                "body-context",
                conduit_chat::MAXIMUM_BODY_CHAT_CONTEXT_BYTES as u32,
            ),
            (
                PortDirection::Output,
                "audio",
                conduit_std_offers::RYAN_PCM_BLOCK_BYTES,
            ),
            (PortDirection::Output, "reply", 4096),
        ]);
    }
    let boundaries = fore
        .into_iter()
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
        })
        .collect();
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
                _ => offer_limit(&cord.source_gear_id),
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
    let mut grants = vec![host
        .standing_microphone_authority_grant("grant/fixture-standing")
        .unwrap()];
    #[cfg(all(feature = "native-model-backing", target_env = "gnu"))]
    if spoken {
        grants.push(host.selected_ryan_body_grant().unwrap());
    }
    if speaker.is_some() {
        grants.push(
            host.continuous_playback_authority_grant("grant/replay-speaker")
                .unwrap(),
        );
    }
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
            authority_grants: &grants,
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &connection_limits,
        &boundaries,
    )
    .unwrap();
    let plan = if let Some(speaker) = &speaker {
        let host_id = &hosts[0].host_id;
        conduit_planner::seal_exact_plan_with_selected_realizations(
            plan,
            &hosts,
            &[speaker
                .continuous_realization_advertisement(host_id.clone())
                .unwrap()],
            &[speaker.resource_observation(host_id.clone(), "sign/replay-speaker-ready".into())],
        )
        .unwrap()
    } else {
        plan
    };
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
    let (body, wake) = body.wake(1, "speech/wake".into()).unwrap();
    let plan = BodyPlan::seal(&wake, vec![BodyPlotPlan { plot, plan }]).unwrap();
    if spoken {
        crate::InstalledRemoteFragment::prove_mixed_provider_table_backing(
            &plan.plots[0].plan.fragments[0],
        );
    }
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
    if spoken {
        let clock = conduit_body::HostPresenceClock::new(
            "clock/pete-replay".into(),
            conduit_body::HostPresenceClockScale::Milliseconds,
            1,
            0,
        )
        .unwrap();
        let presence =
            conduit_body::HostPresenceTable::new(body.body_id.clone(), clock, 30_000).unwrap();
        let context = conduit_body::BodyConversationContext::from_current_truth(
            "Pete",
            &body,
            &wake,
            &presence,
            None,
            &[],
        )
        .unwrap();
        let context = conduit_chat::encode_body_conversation_context(&context).unwrap();
        assert_eq!(
            play.runtime_mut()
                .admit_external_fore("body-context", track, 0, &context)
                .unwrap(),
            RemoteIngressOutcome::Accepted { sequence: 0 }
        );
    }
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut replies = reply_fixture::Replies::default();
    let mut dispatched = BTreeMap::new();
    loop {
        if let Err(error) = play.step() {
            let calls: Vec<_> = play
                .kernel_signs()
                .events()
                .filter(|event| {
                    use conduit_kernel::KernelEventKind::*;
                    event.node.0 != 0
                        && matches!(
                            event.kind,
                            HostCallCompleted | BackFailed | SemanticAbnormal
                        )
                })
                .collect();
            panic!("step failed: {error}; Host Calls dispatched by node: {dispatched:?}; non-capture completions: {calls:?}");
        }
        if let Some(request) = play.next_host_request() {
            *dispatched.entry(request.node.0).or_insert(0usize) += 1;
            let consumed = host
                .complete_remote_microphone_host_call(&mut play, request, || false)
                .unwrap()
                || play
                    .runtime_mut()
                    .begin_whisper_window(request, host.speech_recognition.as_mut(), || false)
                    .unwrap();
            #[cfg(all(
                feature = "playback-fixture",
                feature = "native-model-backing",
                target_env = "gnu"
            ))]
            let consumed = consumed
                || host
                    .begin_fixture_background_generation(&mut play, request)
                    .unwrap();
            let consumed = consumed
                || play
                    .runtime_mut()
                    .complete_portable_host_call(request)
                    .unwrap()
                || play
                    .runtime_mut()
                    .complete_playback_host_call(request)
                    .unwrap()
                || play
                    .runtime_mut()
                    .complete_pcm_conversion_host_call(request)
                    .unwrap();
            #[cfg(all(feature = "native-model-backing", target_env = "gnu"))]
            let consumed = consumed
                || host
                    .complete_remote_voice_host_call(&mut play, request, || false)
                    .unwrap();
            assert!(consumed, "unhandled conversation Host Call");
        }
        play.runtime_mut().poll_microphone_pcm(false).unwrap();
        play.runtime_mut()
            .poll_whisper_window(host.speech_recognition.as_mut())
            .unwrap();
        #[cfg(all(
            feature = "playback-fixture",
            feature = "native-model-backing",
            target_env = "gnu"
        ))]
        if spoken {
            host.poll_fixture_background_generation(&mut play).unwrap();
        }
        if spoken {
            #[cfg(all(feature = "native-model-backing", target_env = "gnu"))]
            if replies.poll(&mut play, root.path(), expected) {
                break;
            }
        } else if let Some(result) = play
            .runtime_mut()
            .take_external_fore("turns", track)
            .unwrap()
        {
            let turn = conduit_tongues::CommittedClipTurn::decode(&result.bytes).unwrap();
            assert_eq!(turn.message().text, expected);
            println!(
                "ordinary checked capture, endpoint and Whisper committed {:?}",
                turn.message().text
            );
            break;
        }
        if Instant::now() >= deadline {
            replies.save_pcm();
            eprintln!("Observed reply PCM: {} frames", replies.frames);
            for fragment in &plan.plots[0].plan.fragments {
                for gear in &fragment.placements {
                    let node = play
                        .kernel_identity()
                        .node_for_placement(&gear.placement_id)
                        .unwrap();
                    let mut last_call = None;
                    let mut last_failure = None;
                    for event in play
                        .kernel_signs()
                        .events()
                        .filter(|event| event.node == node)
                    {
                        use conduit_kernel::KernelEventKind::*;
                        match event.kind {
                            HostCallRequested | HostCallCompleted => last_call = Some(event),
                            BackFailed | SemanticAbnormal => last_failure = Some(event),
                            _ => {}
                        }
                    }
                    eprintln!(
                        "{} {node:?}: last call {last_call:?}, failure {last_failure:?}",
                        gear.kind_id.as_str()
                    );
                }
            }
            panic!("checked conversation Play did not emit output; Host Calls dispatched by node: {dispatched:?}");
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    if spoken {
        replies.save_pcm();
    }
    host.release_remote_fragment(play).unwrap();
    assert_eq!(meter.load(Ordering::Acquire), baseline);
    assert!(host.kernel_resources.is_idle());
}
