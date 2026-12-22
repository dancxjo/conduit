//! Explicit real checkpoint test with synthetic inputs only.
#![cfg(all(
    feature = "native-model-backing",
    target_os = "linux",
    target_arch = "x86_64",
    target_env = "gnu"
))]
#[path = "native_model_infer/allocation.rs"]
#[allow(dead_code)]
mod allocation;
#[path = "common_model_infer/mod.rs"]
mod common;
#[path = "native_model_infer/fixture.rs"]
#[allow(dead_code)]
mod fixture;

use conduit_audio::{
    encode_contiguous_pcm_clip_into, PcmChannelLayout, PcmClipProfile, PcmClipView, PcmFrameHeader,
    PcmSampleRepresentation,
};
use conduit_core::*;
use conduit_data::*;
use conduit_plot::rust_binding::{BoundedBytes, BoundedSequence, NativeRustBinding};
use conduit_std_host::{hosted_native_model::prepare_native_model, ExternalForeInput};
#[path = "common/window_resource.rs"]
mod window_resource;
use window_resource::{imported, synthetic_window};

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
    // Voxudio SEE requires 22,050 Hz. The selected 16,000-sample
    // window is shorter than one second. No implicit rate conversion.
    let profile = PcmClipProfile::new(
        7,
        PcmChannelLayout::Mono,
        PcmSampleRepresentation::Float32LittleEndian,
        22_050,
    )
    .unwrap();
    let mut prior = None;
    let mut encoded = vec![0; 65536];
    let mut samples = vec![0; 64000];
    for (index, seed) in [1, 2, 1].into_iter().enumerate() {
        let start = 91 + index as u64 * 16000;
        let header = PcmFrameHeader::new(
            PcmSampleRepresentation::Float32LittleEndian,
            22_050,
            PcmChannelLayout::Mono,
            1,
            7,
            start,
            false,
        )
        .unwrap();
        let source = synthetic_window(seed);
        let used = encode_contiguous_pcm_clip_into(header, &source, &mut encoded).unwrap();
        let clip = PcmClipView::decode(&encoded[..used]).unwrap();
        assert_eq!(clip.block_count(), 8);
        assert_eq!(*clip.profile().clock_id(), 7);
        clip.copy_payload_into(profile, start, &mut samples)
            .unwrap();
        assert_eq!(samples, source);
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
        let mut sink = allocation::Sink::new();
        let mut probe = allocation::Probe::default();
        let mut events = Vec::new();
        let result = host.run_external_plot_to(
            plan.fragments[0].clone(),
            &inputs,
            &mut sink,
            &mut events,
            &mut probe,
        );
        allocation::stop();
        let report = result.unwrap();
        assert!(matches!(
            report.observations.last().map(|v| &v.kind),
            Some(ObservationKind::PlanTerminal {
                disposition: TerminalDisposition::Completed
            })
        ));
        assert_eq!(
            (probe.phases, probe.calls, probe.bytes, sink.calls),
            (2, 0, 0, 1)
        );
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
        if let Some(ref first) = prior {
            assert_eq!(first == &output, seed == 1);
        } else {
            prior = Some(output);
        }
    }
}
