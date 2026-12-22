use super::{INPUT_BYTES, OUTPUT_BYTES};
use crate::{
    ExternalForeDelivery, ExternalForeInput, ExternalForeOutputAdapter, StdHost, ThreadTimer,
};
use conduit_audio::{PcmChannelLayout, PcmClipView, PcmFrameHeader, PcmSampleRepresentation};
use conduit_core::{
    BaseImplementationId, ConnectionTrack, ObservationKind, PortDirection, TerminalDisposition,
};
use conduit_planner::{ConnectionQueueLimits, ForeBoundaryKey, PlanningOptions};
use std::collections::BTreeMap;

#[derive(Default)]
struct Clips(Vec<(u64, u64, u64, u32)>);

impl ExternalForeOutputAdapter for Clips {
    fn deliver(&mut self, output: ExternalForeDelivery) -> Result<(), String> {
        let clip = PcmClipView::decode(&output.bytes)
            .map_err(|error| format!("invalid output clip: {error:?}"))?;
        let first = clip
            .frames()
            .next()
            .ok_or("missing first PCM frame")?
            .header;
        self.0.push((
            output.sequence,
            first.clock_id(),
            first.start_frame(),
            clip.frame_count(),
        ));
        Ok(())
    }
}

#[test]
fn installed_endpoint_emits_two_clips_in_one_pcm_flow() {
    assert_eq!(run_endpoint(""), 70 * 160);
    assert_eq!(run_endpoint("(trailing-silence-frames = 50)"), 80 * 160);
}

fn run_endpoint(configuration: &str) -> u32 {
    let blocks = [
        true, true, true, false, false, false, false, false, true, true, true, false, false, false,
        false, false,
    ];
    let inputs = blocks
        .into_iter()
        .enumerate()
        .map(|(index, speech)| {
            let start = (index * 1600) as u64;
            let pcm = [if speech { 16 } else { 0 }; 3200];
            let header = PcmFrameHeader::new(
                PcmSampleRepresentation::Signed16LittleEndian,
                16_000,
                PcmChannelLayout::Mono,
                1600,
                7,
                start,
                false,
            )
            .unwrap();
            ExternalForeInput {
                front_port_id: "audio".into(),
                track: ConnectionTrack::Payload,
                bytes: header.encode_frame(&pcm).unwrap(),
            }
        })
        .collect::<Vec<_>>();
    let mut output = Clips::default();
    run_pcm_endpoint(configuration, &inputs, &mut output);
    assert_eq!(output.0.len(), 2);
    assert_eq!((output.0[0].0, output.0[0].1, output.0[0].2), (0, 7, 0));
    assert_eq!((output.0[1].0, output.0[1].1), (1, 7));
    assert!(output.0[1].2 > 0);
    output.0[0].3
}

pub(crate) fn run_pcm_endpoint(
    configuration: &str,
    inputs: &[ExternalForeInput],
    output: &mut dyn ExternalForeOutputAdapter,
) {
    let mut host = StdHost::new();
    host.advertisement
        .capabilities
        .push(conduit_std_offers::speech_endpoint_std_offer());
    host.advertisement
        .capabilities
        .sort_by(|left, right| left.capability_id.cmp(&right.capability_id));
    host.kernel_resources =
        crate::kernel_preparation::KernelResourceLedger::new(&host.advertisement).unwrap();
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profiles = conduit_plot::ProfileCatalog::new();
    conduit_tongues::install_speech_recognition_catalog(&mut startup, &mut profiles).unwrap();
    let source = r#"plot endpoint (
        >> audio: audio/pcm-frames@1...|
        clips: audio/pcm-clip@1...| >>
    ) {
        windows: speech/endpoint-to-clips
        audio >> windows.frames
        windows.clips >> clips
    }"#;
    let source = source.replace(
        "speech/endpoint-to-clips",
        &format!("speech/endpoint-to-clips{configuration}"),
    );
    let checked = conduit_plot::check_syntax_document(
        &conduit_plot::parse_syntax_document(&source),
        &startup,
    )
    .unwrap();
    let authored =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, "endpoint", &profiles).unwrap();
    let ads = [host.advertisement().clone()];
    let choices = conduit_planner::default_expanded_placements(&authored.expanded, &ads).unwrap();
    let boundaries = [
        (PortDirection::Input, "audio", INPUT_BYTES),
        (PortDirection::Output, "clips", OUTPUT_BYTES as u32),
    ]
    .into_iter()
    .map(|(direction, name, byte_capacity)| {
        (
            ForeBoundaryKey {
                direction,
                front_port_id: name.into(),
                track: ConnectionTrack::Payload,
            },
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity,
            },
        )
    })
    .collect();
    let plan = conduit_planner::plan_expanded_authoring_with_options(
        &authored,
        &ads,
        &choices,
        &[BaseImplementationId::from("conduit.base/local@1")],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: OUTPUT_BYTES as u32,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundaries,
    )
    .unwrap();
    let report = host
        .run_external_plot_sequence_to(
            plan.fragments[0].clone(),
            inputs,
            output,
            &mut Vec::new(),
            &mut ThreadTimer,
        )
        .unwrap();
    assert!(report.observations.iter().any(|event| matches!(
        event.kind,
        ObservationKind::PlanTerminal {
            disposition: TerminalDisposition::Completed
        }
    )));
    let kernel = report.kernel.unwrap();
    assert_eq!(kernel.active_play.plan_id, plan.plan_id);
    assert_eq!(
        kernel.value_allocation_capacity_before,
        kernel.value_allocation_capacity_after
    );
}

#[test]
fn utterance_source_checks_with_bounded_silence() {
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profiles = conduit_plot::ProfileCatalog::new();
    conduit_tongues::install_speech_recognition_catalog(&mut startup, &mut profiles).unwrap();
    let source = include_str!("../../../../plots/live-transcript/utterances.conduit");
    let expand = |text: &str| {
        let checked = conduit_plot::check_syntax_document(
            &conduit_plot::parse_syntax_document(text),
            &startup,
        )
        .unwrap();
        conduit_plot::expand_canonical_plot_for_authoring(
            &checked,
            "recognize-utterances",
            &profiles,
        )
    };
    expand(source).unwrap();
    for setting in [
        "minimum-rms-millionths = 999",
        "minimum-rms-millionths = 1000001",
        "onset-window-frames = 2",
        "onset-window-frames = 25",
    ] {
        let invalid = source.replace("trailing-silence-frames = 40", setting);
        assert!(expand(&invalid).is_err());
    }
    for frames in [39, 121] {
        let invalid = source.replace("frames = 40", &format!("frames = {frames}"));
        assert!(expand(&invalid).is_err());
    }
}

#[test]
fn quiet_intermittent_onset_requires_both_checked_settings() {
    // Thirty 10 ms speech frames separated by quieter frames. No three
    // consecutive frames qualify. The original samples must remain unchanged.
    let inputs = (0..11)
        .map(|block| {
            let mut pcm = [0u8; 3200];
            for (frame, samples) in pcm.as_chunks_mut::<320>().0.iter_mut().enumerate() {
                let level: i16 = if block < 6 && frame % 2 == 0 {
                    180
                } else {
                    100
                };
                for (index, sample) in samples.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                    sample.copy_from_slice(
                        &(if index % 2 == 0 { level } else { -level }).to_le_bytes(),
                    );
                }
            }
            let header = PcmFrameHeader::new(
                PcmSampleRepresentation::Signed16LittleEndian,
                16_000,
                PcmChannelLayout::Mono,
                1600,
                7,
                block * 1600,
                false,
            )
            .unwrap();
            ExternalForeInput {
                front_port_id: "audio".into(),
                track: ConnectionTrack::Payload,
                bytes: header.encode_frame(&pcm).unwrap(),
            }
        })
        .collect::<Vec<_>>();
    for setting in [
        "",
        "(minimum-rms-millionths = 4500)",
        "(onset-window-frames = 5)",
    ] {
        let mut output = Clips::default();
        run_pcm_endpoint(setting, &inputs, &mut output);
        assert!(output.0.is_empty());
    }
    let mut output = Clips::default();
    run_pcm_endpoint(
        "(minimum-rms-millionths = 4500, onset-window-frames = 5)",
        &inputs,
        &mut output,
    );
    assert_eq!(output.0, [(0, 7, 0, 99 * 160)]);
}
