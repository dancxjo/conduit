//! Explicit real checkpoint test with synthetic inputs only.
#![cfg(all(
    feature = "native-model-backing",
    target_os = "linux",
    target_arch = "x86_64",
    target_env = "gnu"
))]
#[path = "common/gallery_current.rs"]
mod gallery_current;
#[path = "common/model_sink.rs"]
mod model_sink;
use gallery_current::allocation;
#[path = "common_model_infer/mod.rs"]
mod common;
#[path = "native_model_infer/fixture.rs"]
#[allow(dead_code)]
mod fixture;

use conduit_std_host as host;
use host::hosted_microphone::{PreparedRecognitionWindow, WindowRefusal};
#[allow(dead_code)]
#[path = "committed_chat_face_stream/controlled_action.rs"]
mod controlled_action;
use conduit_core::*;
use conduit_data::*;
use conduit_plot::rust_binding::{BoundedBytes, BoundedSequence, NativeRustBinding};
use conduit_std_host::{hosted_native_model::prepare_native_model, ExternalForeInput};
#[path = "common/window_resource.rs"]
mod window_resource;
use window_resource::imported;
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
    let mut prior = None;
    let mut vectors = Vec::new();
    let mut windows = Vec::new();
    let mut turns = Vec::new();
    let mut samples = vec![0; 64000];
    for (index, seed) in [1, 2, 1].into_iter().enumerate() {
        let raw = tone(seed);
        let turn = controlled_action::controlled_samples("controlled", index as u64 + 1, &raw);
        let interval = turn
            .evidence
            .bind_recognition_clip(&turn.clip)
            .unwrap()
            .interval();
        let (window, observation) = allocation::probe::observe(|| {
            converter.project(interval, &turn.clip, 441, &mut samples)
        });
        assert_eq!(observation.allocation_attempts, 0);
        let window = window.unwrap();
        assert_eq!((window.offset(), window.frames()), (441, 16000));
        assert_eq!(window.source(), turn.qualified_turn().interval());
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
                content_digest: tensor_content_digest(&samples),
                backing: TensorBacking::Inline(BoundedBytes::new(&samples).unwrap()),
            },
        }])
        .unwrap();
        let inputs = [ExternalForeInput {
            front_port_id: "inputs".into(),
            track: ConnectionTrack::Payload,
            bytes: input.encode().unwrap(),
        }];
        let mut sink = model_sink::Sink::new();
        let mut probe = allocation::Timer::new(&host);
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
        windows.push(window);
        turns.push(turn);
        vectors.push(
            raw.as_slice()
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect(),
        );
        if let Some(ref first) = prior {
            assert_eq!(first == &output, seed == 1);
        } else {
            prior = Some(output);
        }
    }
    drop(host);
    let committed = turns[2].qualified_turn();
    assert_ne!(windows[0].source(), committed.interval());
    window_gallery::verify(
        vectors.try_into().unwrap(),
        windows[2],
        windows[0],
        &committed,
    );
}

fn tone(seed: i32) -> Vec<i16> {
    (0..16000)
        .map(|i| {
            (8192.0 * (std::f64::consts::TAU * 440.0 * f64::from(seed * i) / 16000.0).sin()).round()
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
