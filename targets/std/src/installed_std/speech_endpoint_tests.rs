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
    let mut host = StdHost::new();
    host.advertisement
        .capabilities
        .push(conduit_std_offers::speech_endpoint_std_offer());
    let source = r#"plot endpoint (
        >> audio: audio/pcm-frames@1...|
        clips: audio/pcm-clip@1...| >>
    ) {
        windows: speech/endpoint-to-clips
        audio >> windows.frames
        windows.clips >> clips
    }"#;
    let mut output = Clips::default();
    run_pcm_flow(
        &mut host,
        source,
        "endpoint",
        "clips",
        OUTPUT_BYTES as u32,
        &mut output,
    );
    assert_eq!(output.0.len(), 2);
    assert_eq!((output.0[0].0, output.0[0].1, output.0[0].2), (0, 7, 0));
    assert_eq!((output.0[1].0, output.0[1].1), (1, 7));
    assert!(output.0[1].2 > 0);
}

fn run_pcm_flow(
    host: &mut StdHost,
    source: &str,
    entry: &str,
    output_name: &str,
    output_capacity: u32,
    output: &mut dyn ExternalForeOutputAdapter,
) {
    // The fixture explicitly added its offers before planning. Fund that
    // exact advertisement through the same ledger used by native execution.
    host.advertisement
        .capabilities
        .sort_by(|left, right| left.capability_id.cmp(&right.capability_id));
    host.kernel_resources =
        crate::kernel_preparation::KernelResourceLedger::new(&host.advertisement).unwrap();
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profiles = conduit_plot::ProfileCatalog::new();
    conduit_tongues::install_speech_recognition_catalog(&mut startup, &mut profiles).unwrap();
    let checked =
        conduit_plot::check_syntax_document(&conduit_plot::parse_syntax_document(source), &startup)
            .unwrap();
    let authored =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, entry, &profiles).unwrap();
    let ads = [host.advertisement().clone()];
    let choices = conduit_planner::default_expanded_placements(&authored.expanded, &ads).unwrap();
    let boundaries = [
        (PortDirection::Input, "audio", INPUT_BYTES),
        (PortDirection::Output, output_name, output_capacity),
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
    let cords = authored
        .expanded
        .connections
        .iter()
        .map(|cord| {
            let byte_capacity = match cord.sink_port_id.as_str() {
                "clip" => OUTPUT_BYTES,
                "result" => conduit_tongues::MAXIMUM_RECOGNITION_RESULT_BYTES,
                "events" => conduit_tongues::MAXIMUM_RECOGNITION_EVENT_BYTES,
                other => panic!("unexpected speech input {other}"),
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
                    byte_capacity: byte_capacity as u32,
                },
            )
        })
        .collect();
    let plan = conduit_planner::plan_expanded_authoring_with_connection_limits(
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
        &cords,
        &boundaries,
    )
    .unwrap();
    let blocks = [
        true, true, true, false, false, false, false, false, true, true, true, true, true, true,
        true, false, false, false, false, false,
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
    let report = host
        .run_external_plot_sequence_to(
            plan.fragments[0].clone(),
            &inputs,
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

#[cfg(target_os = "linux")]
#[test]
fn installed_recognition_commits_two_utterances_in_one_pcm_flow() {
    use crate::hosted_speech_recognition::{WhisperDiscovery, WhisperLimits};
    use crate::{StdHostComposition, StdHostConfig};
    use std::{fs, os::unix::fs::PermissionsExt, time::Duration};

    let root = std::env::temp_dir().join(format!(
        "conduit-whisper-utterance-proof-{}",
        std::process::id()
    ));
    fs::create_dir(&root).unwrap();
    let executable = root.join("whisper-cli");
    let model = root.join("model");
    fs::write(&model, b"bounded two-turn Whisper fixture").unwrap();
    fs::write(
        &executable,
        r#"#!/bin/sh
while [ "$#" -gt 0 ]; do
    case "$1" in
        --output-file) out=$2; shift ;;
        --file) file=$2; shift ;;
    esac
    shift
done
if [ "$(wc -c < "$file")" -lt 30000 ]; then
    printf 'What time is it?\n' > "${out}.txt"
else
    printf 'What is your name?\n' > "${out}.txt"
fi
"#,
    )
    .unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
    let discovery = WhisperDiscovery::inspect(&executable, &model).unwrap();
    let coverage = crate::hosted_language::tests::fixture_coverage(
        &discovery.provider_identity(),
        "en",
        "language/english",
    );
    let adapter = discovery
        .declare_language_coverage(coverage)
        .unwrap()
        .initialize(WhisperLimits::clip_recognition(1, Duration::from_secs(2)))
        .unwrap();
    let offer = adapter.clip_flow_offer();
    let mut host = StdHost::new_with_whisper_clip_speech_recognition(
        StdHostConfig {
            host_id: "host/two-utterance-fixture".into(),
            boot_id: "boot/two-utterance-fixture".into(),
            offer_generation: conduit_core::OfferGeneration(1),
        },
        StdHostComposition::reference(),
        adapter,
    )
    .unwrap();
    host.advertisement.capabilities.extend([
        conduit_std_offers::speech_endpoint_std_offer(),
        conduit_std_offers::speech_results_to_events_std_offer(),
        conduit_std_offers::recognized_turn_commit_offer(),
        offer,
    ]);

    #[derive(Default)]
    struct Turns(Vec<(u64, conduit_tongues::CommittedUserMessage)>);
    impl ExternalForeOutputAdapter for Turns {
        fn deliver(&mut self, output: ExternalForeDelivery) -> Result<(), String> {
            let message = conduit_tongues::decode_committed_user_message(&output.bytes)
                .map_err(|error| format!("committed message: {error:?}"))?;
            self.0.push((output.sequence, message));
            Ok(())
        }
    }
    let mut turns = Turns::default();
    run_pcm_flow(
        &mut host,
        include_str!("../../../../plots/live-transcript/utterances.conduit"),
        "recognize-utterances",
        "turns",
        conduit_tongues::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES as u32,
        &mut turns,
    );
    let [(first_sequence, first), (second_sequence, second)] = turns.0.as_slice() else {
        panic!("expected exactly two committed turns");
    };
    assert_eq!(
        (*first_sequence, first.text.as_str()),
        (0, "What time is it?")
    );
    assert_eq!(
        (*second_sequence, second.text.as_str()),
        (1, "What is your name?")
    );
    assert_ne!(first.turn_identity, second.turn_identity);
    fs::remove_dir_all(root).unwrap();
}
