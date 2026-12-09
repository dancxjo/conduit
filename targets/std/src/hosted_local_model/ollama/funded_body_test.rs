use super::super::{OllamaDiscovery, DEFAULT_OLLAMA_ENDPOINT};
use crate::{StdHost, StdHostComposition, StdHostConfig};
use conduit_ai::{LocalModelKindProfile, ModelDerivedResult};
use conduit_body::{
    Body, BodyPlan, BodyPlayIdentity, BodyPlotPlan, BodyWorkset, PreparedBodyFragment, ResidentPlot,
};
use conduit_core::{
    port_id, BaseImplementationId, ConnectionTrack, OfferGeneration, PortDirection,
};
use conduit_kernel::scheduler::{RemoteIngressOutcome, SchedulerStatus};
use conduit_planner::{
    default_expanded_placements, plan_expanded_authoring_with_options, ConnectionQueueLimits,
    ForeBoundaryKey, PlanningOptions,
};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ProfileCatalog, StartupCatalog,
};
use std::{
    collections::BTreeMap,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

#[test]
#[ignore = "requires an installed local Ollama completion model"]
fn checked_body_play_dispatches_two_funded_generation_calls() {
    exercise_thinking(ThinkingOutput::Result);
}

#[test]
#[ignore = "requires an installed local Ollama completion model"]
fn checked_body_play_projects_two_generated_replies_to_text() {
    exercise_thinking(ThinkingOutput::Text);
}

#[cfg(all(
    feature = "native-model-backing",
    target_arch = "x86_64",
    target_env = "gnu"
))]
#[path = "thinking_voice_test.rs"]
mod thinking_voice;

#[cfg(all(
    feature = "native-model-backing",
    target_arch = "x86_64",
    target_env = "gnu"
))]
#[test]
#[ignore = "requires reviewed local Ryan assets, native worker and Ollama"]
fn checked_body_play_renders_generated_replies_as_ryan_pcm() {
    exercise_thinking(ThinkingOutput::Voice);
}

#[cfg(all(
    feature = "native-model-backing",
    target_arch = "x86_64",
    target_env = "gnu"
))]
#[test]
#[ignore = "requires reviewed local Ryan assets, native worker and Ollama"]
fn checked_body_play_funds_ryan_voice_to_pcm() {
    exercise_thinking(ThinkingOutput::FundedVoice);
}

#[test]
#[ignore = "requires an installed local Ollama completion model"]
fn checked_body_play_funds_two_committed_speech_replies() {
    exercise_thinking(ThinkingOutput::Segment);
}

#[cfg(all(
    feature = "native-model-backing",
    target_arch = "x86_64",
    target_env = "gnu"
))]
#[path = "checked_model_image_test.rs"]
mod checked_model_image;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ThinkingOutput {
    Result,
    #[cfg(all(
        feature = "native-model-backing",
        target_arch = "x86_64",
        target_env = "gnu"
    ))]
    CheckedModel,
    Text,
    Segment,
    #[cfg(all(
        feature = "native-model-backing",
        target_arch = "x86_64",
        target_env = "gnu"
    ))]
    Voice,
    #[cfg(all(
        feature = "native-model-backing",
        target_arch = "x86_64",
        target_env = "gnu"
    ))]
    FundedVoice,
    #[cfg(all(
        feature = "native-model-backing",
        target_arch = "x86_64",
        target_env = "gnu"
    ))]
    CheckedVoice,
}

#[cfg(all(
    feature = "native-model-backing",
    target_arch = "x86_64",
    target_env = "gnu"
))]
fn checked_voice_output(output: &ThinkingOutput) -> bool {
    *output == ThinkingOutput::CheckedVoice
}

#[cfg(not(all(
    feature = "native-model-backing",
    target_arch = "x86_64",
    target_env = "gnu"
)))]
fn checked_voice_output(_: &ThinkingOutput) -> bool {
    false
}

fn exercise_thinking(output: ThinkingOutput) {
    #[cfg(all(
        feature = "native-model-backing",
        target_arch = "x86_64",
        target_env = "gnu"
    ))]
    let render_voice = matches!(
        output,
        ThinkingOutput::Voice | ThinkingOutput::FundedVoice | ThinkingOutput::CheckedVoice
    );
    #[cfg(all(
        feature = "native-model-backing",
        target_arch = "x86_64",
        target_env = "gnu"
    ))]
    let funded_voice = output == ThinkingOutput::FundedVoice;
    #[cfg(not(all(
        feature = "native-model-backing",
        target_arch = "x86_64",
        target_env = "gnu"
    )))]
    let render_voice = false;
    #[cfg(not(all(
        feature = "native-model-backing",
        target_arch = "x86_64",
        target_env = "gnu"
    )))]
    let funded_voice = false;
    let ordered = checked_voice_output(&output);
    let commit_only = output == ThinkingOutput::Segment;
    let project_text = output != ThinkingOutput::Result;
    let name = std::env::var("PETE_OLLAMA_TEST_MODEL").unwrap();
    let adapter = OllamaDiscovery::discover_at(DEFAULT_OLLAMA_ENDPOINT, &name)
        .unwrap()
        .initialize(4096, vec![LocalModelKindProfile::GenerateFlow])
        .unwrap();
    #[cfg(all(
        feature = "native-model-backing",
        target_arch = "x86_64",
        target_env = "gnu"
    ))]
    let checked_image = matches!(
        output,
        ThinkingOutput::CheckedModel | ThinkingOutput::CheckedVoice
    );
    #[cfg(not(all(
        feature = "native-model-backing",
        target_arch = "x86_64",
        target_env = "gnu"
    )))]
    let checked_image = false;
    let config = StdHostConfig {
        host_id: "host/funded-generation".into(),
        boot_id: "boot/funded-generation".into(),
        offer_generation: OfferGeneration(1),
    };
    let mut host = if checked_image {
        #[cfg(all(
            feature = "native-model-backing",
            target_arch = "x86_64",
            target_env = "gnu"
        ))]
        {
            checked_model_image::host(config, &adapter, &name, render_voice)
        }
        #[cfg(not(all(
            feature = "native-model-backing",
            target_arch = "x86_64",
            target_env = "gnu"
        )))]
        unreachable!("checked model test requires the native host")
    } else {
        StdHost::new_with_local_model_capabilities(
            config,
            StdHostComposition::minimal(),
            Box::new(adapter),
            commit_only
                .then(conduit_std_offers::generated_reply_commit_offer)
                .into_iter()
                .collect(),
        )
        .unwrap()
    };
    if !render_voice && !checked_image {
        let mut bounds = crate::kernel_preparation::image_test_fixture::bounds();
        if commit_only {
            bounds.heap_arena_bytes = 300 * 1024 * 1024;
        }
        host.kernel_resources.bind_image_bounds(&bounds).unwrap();
    }
    #[cfg(all(
        feature = "native-model-backing",
        target_arch = "x86_64",
        target_env = "gnu"
    ))]
    let authority = render_voice
        .then(|| {
            if checked_image {
                host.selected_ryan_body_grant().unwrap()
            } else {
                thinking_voice::attach(&mut host)
            }
        })
        .into_iter()
        .collect::<Vec<_>>();
    #[cfg(not(all(
        feature = "native-model-backing",
        target_arch = "x86_64",
        target_env = "gnu"
    )))]
    let authority = Vec::new();

    if funded_voice {
        let mut bounds = crate::kernel_preparation::image_test_fixture::bounds();
        bounds.heap_arena_bytes = 1100 * 1024 * 1024;
        bounds.evidence_items = 32768;
        host.kernel_resources.bind_image_bounds(&bounds).unwrap();
    }

    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    conduit_ai::install_llm_semantic_catalog(&mut startup, &mut profiles).unwrap();
    let source = r#"plot thinking (
        >> requests: llm/generation-request@1...|
        results: llm/generated-result@1...| >>
    ) {
        model: llm/generate-flow(maximum-input-bytes = 256, maximum-output-bytes = 4096, maximum-work-units = 128, maximum-history-items = 0)
        requests >> model.request
        model.result >> results
    }"#;
    let projected_source;
    let source = if project_text {
        conduit_ai::install_model_text_catalog(&mut startup, &mut profiles).unwrap();
        projected_source = source
            .replace("llm/generated-result@1...| >>", "Text...| >>")
            .replace("model.result >> results",
                "speakable: llm/result-flow-to-text\n        model.result >> speakable.result\n        speakable.text >> results");
        projected_source.as_str()
    } else {
        source
    };
    let mut voiced_source;
    let source = if render_voice {
        conduit_tongues::install_speech_catalogs(&mut startup, &mut profiles).unwrap();
        voiced_source = source.replace("results: Text...| >>", "results: audio/pcm-frames@1...| >>")
            .replace("speakable.text >> results", r#"commit: speech/commit-generated-replies
        voice: speech/synthesize-stream(language-request = {language: "language/english", variety: none(empty), variety_policy: language_sufficient(empty)}, maximum-output-bytes=705600, maximum-audio-millis=16000, maximum-segments=8)
        speakable.text >> commit.generated
        commit.segments >> voice.text
        voice.audio >> results"#);
        if ordered {
            voiced_source = voiced_source
                .replace("audio/pcm-frames@1", "audio/pcm-reply-event@1")
                .replace("speech/commit-generated-replies", "speech/commit-reply-events")
                .replace("speech/synthesize-stream", "speech/synthesize-reply-events")
                .replace("maximum-output-bytes=705600, maximum-audio-millis=16000, maximum-segments=8",
                         "maximum-output-bytes=176400, maximum-audio-millis=4000, maximum-segments=1, maximum-replies=2");
        }
        voiced_source.as_str()
    } else {
        source
    };
    let segment_source;
    let source = if commit_only {
        conduit_tongues::install_speech_commit_catalog(&mut startup, &mut profiles).unwrap();
        segment_source = source
            .replace("results: Text...| >>", "results: speech/speakable-text@1...| >>")
            .replace("speakable.text >> results", "commit: speech/commit-generated-replies\n        speakable.text >> commit.generated\n        commit.segments >> results");
        segment_source.as_str()
    } else {
        source
    };
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let authored = expand_canonical_plot_for_authoring(&checked, "thinking", &profiles).unwrap();
    let advertisements = [host.advertisement().clone()];
    let choices = default_expanded_placements(&authored.expanded, &advertisements).unwrap();
    let track = ConnectionTrack::Payload;
    let output_bytes = if ordered {
        conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_INPUT_BYTES
    } else if render_voice {
        conduit_std_offers::RYAN_PCM_BLOCK_BYTES
    } else {
        4096
    };
    let boundaries = BTreeMap::from(
        [
            (PortDirection::Input, "requests", 256),
            (PortDirection::Output, "results", output_bytes),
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
    let plan = plan_expanded_authoring_with_options(
        &authored,
        &advertisements,
        &choices,
        &[BaseImplementationId::from("conduit.base/local@1")],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: if render_voice || commit_only || checked_image {
                4096
            } else {
                65536
            },
            authority_grants: &authority,
            protected_resource_grants: &[],
            line_offers: &[],
        },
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
        "thinking/born".into(),
    )
    .unwrap();
    let wake = body.wake(1, "thinking/wake".into()).unwrap().1;
    let body_plan = BodyPlan::seal(&wake, vec![BodyPlotPlan { plot, plan }]).unwrap();
    let body_play = BodyPlayIdentity::bind(&body_plan, 1);
    let scope =
        PreparedBodyFragment::prepare_for_host(&wake, &body_plan, &body_play, host.advertisement())
            .unwrap();
    #[cfg(all(
        feature = "native-model-backing",
        target_arch = "x86_64",
        target_env = "gnu"
    ))]
    if render_voice {
        crate::InstalledRemoteFragment::prove_reply_committer_host_backing(scope.fragment());
        crate::InstalledRemoteFragment::prove_ryan_provider_metadata(scope.fragment(), &host);
        let retention = crate::RemoteSignRetention {
            event_items: 8192,
            remote_items: 8192,
        };
        if checked_image {
            checked_model_image::render_voice(&mut host, scope);
        } else if funded_voice {
            let memory = host.kernel_resources.image_memory_observer();
            let baseline = memory.load(Ordering::Acquire);
            assert!(host
                .prepare_funded_remote_fragment(scope)
                .err()
                .unwrap()
                .contains("does not fund the Ryan provider"));
            assert_eq!(memory.load(Ordering::Acquire), baseline);
            let probe = crate::allocation_probe::begin();
            let admitted = host.prepare_funded_ryan_fixture(scope, retention).unwrap();
            let requested = probe.finish_bytes();
            let charged = memory.load(Ordering::Acquire) - baseline;
            assert!(charged > 768 * 1024 * 1024);
            assert!(requested < charged);
            println!(
                "funded Ryan Body Play={} reserved={charged} preparation_requested={requested}",
                admitted.identity().active_play_id.as_str(),
            );
            thinking_voice::render(&mut host, admitted, false);
            assert_eq!(memory.load(Ordering::Acquire), baseline);
            assert!(host.kernel_resources.is_idle());
        } else {
            let admitted = host
                .prepare_fixture_remote_fragment(scope.fragment(), retention)
                .unwrap();
            thinking_voice::render(&mut host, admitted, false);
        }
        return;
    }
    let memory = host.kernel_resources.image_memory_observer();
    let used = || memory.load(Ordering::Acquire);
    let baseline = used();
    let probe = crate::allocation_probe::begin();
    let mut admitted = host.prepare_funded_remote_fragment(scope).unwrap();
    let preparation_bytes = probe.finish_bytes();
    let leased = used() - baseline;
    assert!(leased > 24 * 1024 * 1024);
    assert!(
        preparation_bytes <= leased,
        "preparation requested {preparation_bytes} against {leased} charged bytes"
    );
    assert!(admitted.identity().has_canonical_id());
    println!(
        "thinking Plan={} Play={} leased={leased} preparation_requested={preparation_bytes}",
        admitted.identity().plan_id.as_str(),
        admitted.identity().active_play_id.as_str(),
    );

    let context = conduit_ai::encode_generation_context(
        "Reply with only the word stated in the evidence.",
        r#"{"word":"steady"}"#,
    )
    .unwrap();
    let mut previous_run = None;
    for (sequence, prompt) in [b"Reply with one word: ready.".as_slice(), &context]
        .into_iter()
        .enumerate()
    {
        let sequence = sequence as u64;
        assert_eq!(
            admitted
                .runtime_mut()
                .admit_external_fore("requests", track, sequence, prompt)
                .unwrap(),
            RemoteIngressOutcome::Accepted { sequence },
        );
        let deadline = Instant::now() + Duration::from_secs(30);
        let result = loop {
            admitted.step().unwrap();
            if let Some(call) = admitted.next_host_request() {
                if !host
                    .begin_fixture_background_generation(&mut admitted, call)
                    .unwrap()
                {
                    assert!(admitted
                        .runtime_mut()
                        .complete_portable_host_call(call)
                        .unwrap());
                }
            }
            host.poll_fixture_background_generation(&mut admitted)
                .unwrap();
            if let Some(result) = admitted
                .runtime_mut()
                .take_external_fore("results", track)
                .unwrap()
            {
                break result;
            }
            assert!(
                Instant::now() < deadline,
                "funded thinking did not return a result"
            );
            std::thread::sleep(Duration::from_millis(5));
        };
        if commit_only {
            let segment = conduit_tongues::decode_speakable_segment(&result.bytes).unwrap();
            let expected = if sequence == 0 { "ready" } else { "steady" };
            assert!(segment.text.to_ascii_lowercase().contains(expected));
            assert_eq!(u64::from(segment.sequence), sequence);
            println!(
                "funded speakable reply sequence={sequence} bytes={}",
                segment.text.len()
            );
        } else if project_text {
            let text = std::str::from_utf8(&result.bytes).unwrap();
            let expected = if sequence == 0 { "ready" } else { "steady" };
            assert!(text.to_ascii_lowercase().contains(expected), "{text}");
            println!("projected reply sequence={sequence} bytes={}", text.len());
        } else {
            let decoded: ModelDerivedResult = serde_json::from_slice(&result.bytes).unwrap();
            assert!(!decoded.payload.is_empty());
            assert_ne!(previous_run.as_ref(), Some(&decoded.run_identity));
            previous_run = Some(decoded.run_identity);
            println!(
                "funded thinking sequence={sequence} work={}",
                decoded.accounting.work_units
            );
        }
        assert_eq!(used(), baseline + leased);
    }
    admitted
        .runtime_mut()
        .close_external_fore("requests", track)
        .unwrap();
    assert!((0..32).any(|_| {
        let status = admitted.step().unwrap();
        if let Some(call) = admitted.next_host_request() {
            assert!(admitted
                .runtime_mut()
                .complete_portable_host_call(call)
                .unwrap());
        }
        status == SchedulerStatus::Drained
    }));
    host.release_remote_fragment(admitted).unwrap();
    assert_eq!(used(), baseline);
}
