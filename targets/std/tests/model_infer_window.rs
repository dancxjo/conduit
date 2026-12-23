//! Explicit real checkpoint test with synthetic inputs only.
#![cfg(all(
    feature = "native-model-backing",
    target_os = "linux",
    target_arch = "x86_64",
    target_env = "gnu"
))]
#[path = "../../../semantics/face/tests/common/mod.rs"]
mod face_fixture;
#[path = "common/gallery_current.rs"]
mod gallery_current;
#[path = "replan_common/expression.rs"]
#[allow(dead_code)]
mod installed;
#[path = "common/model_sink.rs"]
mod model_sink;
use gallery_current::allocation;
#[path = "common_model_infer/mod.rs"]
mod common;
#[path = "native_model_infer/fixture.rs"]
#[allow(dead_code)]
mod fixture;

use conduit_std_host as host;
use host::hosted_microphone::{BoundPlaybackEcho, PreparedRecognitionWindow, WindowRefusal};
#[allow(dead_code)]
#[path = "committed_chat_face_stream/controlled_action.rs"]
mod controlled_action;
#[path = "common/window_decision.rs"]
mod window_decision;
#[path = "common/window_playback.rs"]
mod window_playback;
use conduit_core::*;
use conduit_data::*;
use conduit_plot::rust_binding::{BoundedBytes, BoundedSequence, NativeRustBinding};
use conduit_std_host::{hosted_native_model::prepare_native_model, ExternalForeInput};
#[path = "common/gallery_expression.rs"]
mod checked;
#[path = "../../../plots/live-conversation/proof/familiarity.rs"]
mod proof;
#[path = "common/window_resource.rs"]
mod window_resource;
#[path = "common/window_voices.rs"]
mod window_voices;
use window_resource::imported;
#[path = "common/window_introduction.rs"]
mod introduction;
#[path = "common/window_scanout.rs"]
mod scanout;
#[path = "common/window_enrollment.rs"]
mod window_enrollment;
#[path = "common/window_gallery.rs"]
mod window_gallery;

#[test]
#[ignore = "requires explicit pinned graph and installed ORT"]
fn window_through_ordinary_play() {
    let (mut host, plan) = common::host_plan(
        include_str!("fixtures/model-window-f32.conduit"),
        |signature| {
            let model = imported(signature);
            Box::new(
                prepare_native_model(
                    model,
                    fixture::worker(),
                    fixture::profile(),
                    fixture::grant(),
                )
                .unwrap(),
            )
        },
    );
    let converter = PreparedRecognitionWindow::prepare().unwrap();
    let (mut playback_case, playback_program) = installed::case_for_source(
        host::StdHostConfig {
            host_id: "host/playback-policy".into(),
            boot_id: "boot/playback-policy".into(),
            offer_generation: OfferGeneration(1),
        },
        window_playback::SOURCE,
        window_playback::ENTRY,
        true,
    );
    let mut playback_clear = |bound: &BoundPlaybackEcho, accounted| {
        let bytes = window_playback::input(&playback_program, bound, accounted);
        let expected = playback_program.evaluate(&bytes).unwrap() == [1];
        let input = [ExternalForeInput {
            front_port_id: "evidence".into(),
            track: ConnectionTrack::Payload,
            bytes,
        }];
        window_decision::run(&mut playback_case, &input, "clear", expected)
    };
    let mut prior = None;
    let mut vectors = Vec::new();
    let mut query_turn = None;
    let mut second_turn = None;
    let mut unknown_turn = None;
    let mut samples = vec![0; 64000];
    // Synthetic producer identities use the same clock derivation as the
    // installed microphone. The inference worker is not the source.
    let source = |boot: &str| {
        host::hosted_microphone::FiniteCaptureSource::bind(
            &bind_active_play(
                &"proof/plan".into(),
                &"proof/microphone".into(),
                &boot.into(),
                1,
            ),
            &"proof/placement".into(),
        )
        .unwrap()
    };
    let active = source("boot/a");
    let replacement = source("boot/b");
    let introductions =
        std::env::var_os(window_gallery::PRODUCER).map(|_| introduction::exercise());
    let mut enrollment = introductions
        .as_ref()
        .map(|_| window_enrollment::Enrollment::prepare());
    for (seed, sequence, producer, offer) in [
        (3, 0, active, Some((0, "intro/declined", "consent_missing"))),
        (
            1,
            1,
            active,
            Some((0, "intro/second", "confirmation_missing")),
        ),
        (1, 1, active, Some((0, "intro/first", "eligible"))),
        (1, 1, active, Some((1, "intro/second", "repeated_evidence"))),
        (
            2,
            2,
            replacement,
            Some((1, "intro/second", "uncertain_source")),
        ),
        (2, 2, active, Some((1, "intro/second", "eligible"))),
        (4, 3, active, Some((1, "intro/second", "eligible"))),
        (
            2,
            4,
            active,
            Some((1, "intro/second", "capacity_exhausted")),
        ),
        (1, 4, active, None),
        (1, 4, replacement, None),
        (2, 5, active, None),
        (3, 6, active, None),
    ] {
        let index = vectors.len();
        let raw = tone(seed);

        let turn =
            controlled_action::controlled_on_clock("controlled", sequence, &raw, producer.clock());
        let bound = turn.evidence.bind_recognition_clip(&turn.clip).unwrap();
        let interval = bound.interval();
        // This isolated tone source has no output device. A live owner
        // would need independent output coverage for the same interval.
        assert!(!playback_clear(&bound, false));
        let clear = playback_clear(&bound, true);
        let qualified = producer.qualify(interval).unwrap();
        if let Some((slot, session, expected)) = offer {
            if let Some(enrollment) = enrollment.as_mut() {
                let decision = enrollment.offer(
                    slot,
                    introductions.as_ref().unwrap().evidence(session, slot),
                    active.qualify(interval) == Some(qualified),
                    qualified,
                    bound.summary(),
                    clear,
                );
                assert_eq!(decision, expected);
                if decision != "eligible" {
                    let event = conduit_tongues::decode_recognition_event(
                        turn.qualified_turn().user_event().unwrap(),
                    )
                    .unwrap();
                    let message = conduit_tongues::committed_user_message(&event)
                        .unwrap()
                        .unwrap();
                    assert_eq!(message.text, "controlled");
                    assert!(!message.turn_identity.is_empty());
                    continue;
                }
            } else if expected != "eligible" {
                continue;
            }
        }
        if !clear {
            continue;
        }
        if index == 4 {
            assert!(active.qualify(interval).is_none());
        }
        let (window, observation) = allocation::probe::observe(|| {
            qualified.project(&converter, &turn.clip, 441, &mut samples)
        });
        assert_eq!(observation.allocation_attempts, 0);
        let window = window.unwrap();
        assert_eq!((window.offset(), window.frames()), (441, 16000));
        assert_eq!(
            Some(window.source()),
            producer.qualify(turn.qualified_turn().interval())
        );
        let (output, features) = encode(&mut host, &plan, &samples);
        if index == 3 {
            query_turn = Some(turn);
        } else if index == 5 {
            second_turn = Some(turn);
        } else if index == 6 {
            unknown_turn = Some(turn);
        }
        vectors.push((window.source(), features));
        if let Some(ref first) = prior {
            assert_eq!(first == &output, seed == 1);
        } else {
            prior = Some(output);
        }
    }
    // Only the parent runs the optional device-free comparison. Never
    // insert its examples into the independently recovered tone gallery.
    if std::env::var_os(window_gallery::PRODUCER).is_none() {
        if let Some(path) = std::env::var_os("CONDUIT_TEST_SYNTHETIC_VOICES") {
            window_voices::compare(
                &path,
                [source("boot/enroll"), source("boot/query")],
                &converter,
                |samples| encode(&mut host, &plan, samples).1,
            );
        }
    }
    drop(host);
    let query_turn = query_turn.unwrap();
    window_gallery::verify(
        introductions.map(introduction::Decisions::bindings),
        vectors.try_into().unwrap(),
        active,
        &query_turn.qualified_turn(),
        &second_turn.unwrap().qualified_turn(),
        &unknown_turn.unwrap().qualified_turn(),
    );
}

fn encode(host: &mut host::StdHost, plan: &Plan, samples: &[u8]) -> (NamedTensorBundle, Vec<f32>) {
    let input = NamedTensorBundle::from_values(vec![NamedTensor {
        name: "window".into(),
        value: TensorValue {
            element: TensorElement::F32,
            dimensions: BoundedSequence::try_from_iter([16000, 1]).unwrap(),
            axes: BoundedSequence::try_from_iter(
                [TensorAxisRole::Time, TensorAxisRole::Channel].map(|role| TensorAxis {
                    role,
                    identity: None,
                    unit: None,
                }),
            )
            .unwrap(),
            content_digest: tensor_content_digest(samples),
            backing: TensorBacking::Inline(BoundedBytes::new(samples).unwrap()),
        },
    }])
    .unwrap();
    let inputs = [ExternalForeInput {
        front_port_id: "inputs".into(),
        track: ConnectionTrack::Payload,
        bytes: input.encode().unwrap(),
    }];
    let mut sink = model_sink::Sink::new();
    let mut probe = allocation::Timer::new(host);
    let mut events = Vec::new();
    let result = host.run_external_plot_to(
        plan.fragments[0].clone(),
        &inputs,
        &mut sink,
        &mut events,
        &mut probe,
    );
    let report = result.unwrap();
    assert!(matches!(
        report.observations.last().map(|v| &v.kind),
        Some(ObservationKind::PlanTerminal {
            disposition: TerminalDisposition::Completed
        })
    ));
    probe.assert_no_play_allocation();
    assert_eq!(sink.calls, 1);
    let output = NamedTensorBundle::decode(&sink.bytes[..sink.length]).unwrap();
    assert_eq!(output.get().len(), 1);
    let item = &output.get()[0];
    assert_eq!(item.name, "features");
    assert_eq!(item.value.dimensions.as_slice(), [1, 256]);
    let TensorBacking::Inline(raw) = &item.value.backing else {
        panic!()
    };
    assert_eq!(raw.as_slice().len(), 1024);
    assert!(raw
        .as_slice()
        .as_chunks::<4>()
        .0
        .iter()
        .all(|v| f32::from_le_bytes(*v).is_finite()));
    let features = raw
        .as_slice()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    (output, features)
}

fn tone(seed: i32) -> Vec<i16> {
    let frequency = if seed == 4 {
        881.0
    } else {
        440.0 * f64::from(seed)
    };
    (0..16000)
        .map(|i| {
            (8192.0 * (std::f64::consts::TAU * frequency * f64::from(i) / 16000.0).sin()).round()
                as i16
        })
        .collect()
}

#[test]
fn rational_grid_preserves_phase_across_clip_blocks_and_rejects_foreign_input() {
    let converter = PreparedRecognitionWindow::prepare().unwrap();
    let turn = controlled_action::controlled_samples("controlled", 1, &tone(1));
    let interval = turn
        .evidence
        .bind_recognition_clip(&turn.clip)
        .unwrap()
        .interval();
    let mut output = vec![0xaa; 64000];
    let mut foreign = turn.clip.clone();
    *foreign.last_mut().unwrap() ^= 1;
    for (clip, offset, why) in [
        (&foreign, 441, WindowRefusal::DifferentClip),
        (&turn.clip, 0, WindowRefusal::InsufficientContext),
        (&turn.clip, 6050, WindowRefusal::InsufficientContext),
        (&turn.clip, u32::MAX, WindowRefusal::InvalidExtent),
    ] {
        assert_eq!(
            converter.project(interval, clip, offset, &mut output),
            Err(why)
        );
        assert!(output.iter().all(|&b| b == 0xaa));
    }
    let window = converter
        .project(interval, &turn.clip, 441, &mut output)
        .unwrap();
    for (i, bytes) in output.as_chunks::<4>().0.iter().enumerate() {
        let expected = 0.25 * (std::f64::consts::TAU * 440.0 * (i + 441) as f64 / 22050.0).sin();
        assert!(
            (f64::from(f32::from_le_bytes(*bytes)) - expected).abs() < 0.0001,
            "sample {i}"
        );
    }
    let mut subset = [0; 400];
    let overlap = converter
        .project(interval, &turn.clip, 447, &mut subset)
        .unwrap();
    assert_eq!(subset, output[24..424]);
    assert_ne!(window, overlap);
    assert_eq!(window.source(), overlap.source());
}
