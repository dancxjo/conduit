use super::RecordingTimer;
use crate::hosted_audio::{
    AlsaPlaybackObservation, FakePlaybackBehavior, HostedPlaybackSelection, PlaybackLifecycle,
};
use crate::{RunControl, RunControlRequestId, StdHost, StdHostComposition, StdHostConfig};
use conduit_core::{
    BaseImplementationId, BootId, HostId, ObservationKind, OfferGeneration, TerminalDisposition,
};
use std::collections::BTreeMap;

fn host(behavior: FakePlaybackBehavior) -> StdHost {
    let config = StdHostConfig {
        host_id: HostId::from("audio-fixture-host"),
        boot_id: BootId::from("audio-fixture-boot"),
        offer_generation: OfferGeneration(7),
    };
    let selection = HostedPlaybackSelection::deterministic_fake(
        AlsaPlaybackObservation {
            card_index: 0,
            card_id: "FIXTURE".into(),
            card_name: "Deterministic fixture".into(),
            device: 0,
            device_name: "Finite PCM sink".into(),
            base_identity: "fixture-base".into(),
        },
        config.boot_id.clone(),
        config.offer_generation,
        behavior,
    );
    StdHost::new_with_playback(config, StdHostComposition::reference(), selection)
        .expect("fixture selection matches exact host identity")
}

fn plot() -> conduit_plot::CheckedPlot {
    conduit_plot::parse(
        "plot audio_fixture {\n source: conduit-proof/pcm-specimen-source\n output: audio/play\n source.audio >> output.audio\n}\n",
        &crate::installed_std::test_catalog(),
    )
    .expect("audio fixture Plot is valid")
}

fn fragment(host: &StdHost, with_authority: bool) -> Result<conduit_core::PlanFragment, String> {
    let plot = plot();
    let advertisements = [host.advertisement().clone()];
    let grants = if with_authority {
        vec![host.playback_authority_grant("grant/test-audio-play")?]
    } else {
        Vec::new()
    };
    let realization = host
        .playback
        .as_ref()
        .expect("fixture host has playback")
        .realization_advertisement(host.advertisement().host_id.clone());
    let observation = host
        .playback
        .as_ref()
        .expect("fixture host has playback")
        .resource_observation(
            host.advertisement().host_id.clone(),
            conduit_core::SignId::from("sign/test-playback-ready"),
        );
    let plan = conduit_planner::plan_selected_realizations_with_characteristics_and_authority(
        &plot,
        conduit_planner::SelectedRealizationPlanning {
            hosts: &advertisements,
            bases: &[BaseImplementationId::from("conduit.base/local@1")],
            requirements: &BTreeMap::new(),
            advertisements: &[realization],
            observations: &[observation],
            policies: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: conduit_semantic_catalog::AUDIO_PLAY_ALSA_PCM_BLOCK_BYTES,
            authority_grants: &grants,
        },
    )
    .map_err(|error| format!("plan audio fixture: {error:?}"))?;
    Ok(plan.fragments[0].clone())
}

#[test]
fn exact_grant_and_resource_run_bounded_specimen_through_production_kernel() {
    let mut host = host(FakePlaybackBehavior::Success);
    let fragment = fragment(&host, true).unwrap();
    let playback = fragment
        .placements
        .iter()
        .find(|placement| placement.kind_id.as_str() == conduit_semantic_catalog::AUDIO_PLAY_KIND)
        .unwrap();
    assert_eq!(playback.resources.len(), 1);
    assert_eq!(playback.authority.len(), 1);
    assert!(!playback.resources[0].pool_id.as_str().contains("default"));
    assert_eq!(
        playback.execution_profile_id.as_str(),
        conduit_std_offers::AUDIO_PLAY_ALSA_HW_PROFILE
    );
    assert_eq!(fragment.connections.len(), 1);
    assert_eq!(fragment.connections[0].item_capacity, 1);
    assert_eq!(
        fragment.connections[0].byte_capacity,
        conduit_semantic_catalog::AUDIO_PLAY_ALSA_PCM_BLOCK_BYTES
    );

    let report = host
        .run_fragment_to(
            fragment,
            &mut Vec::with_capacity(2_048),
            &mut RecordingTimer { waits: Vec::new() },
        )
        .expect("fixture PCM runs through installed production kernel");
    assert!(matches!(
        report.observations.last().map(|item| &item.kind),
        Some(ObservationKind::PlanTerminal {
            disposition: TerminalDisposition::Completed
        })
    ));
    let kernel = report.kernel.unwrap();
    assert_eq!(kernel.playback.len(), 1);
    let playback = &kernel.playback[0];
    assert_eq!(playback.lifecycle, PlaybackLifecycle::StoppedClosed);
    assert_eq!(playback.metrics.blocks_committed, 96);
    assert_eq!(playback.metrics.frames_committed, 24_576);
    assert_eq!(playback.metrics.underruns, 0);
    assert_eq!(playback.backend, "deterministic-playback-fixture@1");
    assert_eq!(kernel.post_play_start_allocations, 0);
}

#[test]
fn speech_conversion_feeds_the_selected_playback_base_through_plan_and_play() {
    let mut catalog = crate::installed_std::test_catalog();
    let mut startup = catalog.startup_catalog().unwrap();
    conduit_tongues::install_speech_synthesis_catalog(&mut startup, &mut catalog).unwrap();
    let source = "plot spoken_audio {\n synthesize: speech/synthesize(language-request = { language: \"language/english\", variety: none(empty), variety_policy: language_sufficient(empty) }, maximum-output-bytes = 32768)\n convert: audio/convert-pcm-profile(output-sample-rate-hz = 48000, output-channel-layout = \"stereo-left-right\")\n output: audio/play\n \"Rosehip\" >> synthesize.text\n synthesize.audio >> convert.audio\n convert.converted >> output.audio\n}\n";
    let checked =
        conduit_plot::check_syntax_document(&conduit_plot::parse_syntax_document(source), &startup)
            .unwrap();
    let plot = conduit_plot::expand_canonical_plot(&checked, "spoken_audio", &catalog).unwrap();
    let mut host = host(FakePlaybackBehavior::Success);
    let advertisements = [host.advertisement().clone()];
    let grant = host
        .playback_authority_grant("grant/converted-speech-playback")
        .unwrap();
    let placements = conduit_planner::default_expanded_placements(&plot, &advertisements).unwrap();
    let queues = plot
        .connections
        .iter()
        .map(|cord| {
            let byte_capacity = match (cord.source_port_id.as_str(), cord.sink_port_id.as_str()) {
                (_, "text") => conduit_tongues::MAXIMUM_TEXT_BYTES,
                ("audio", "audio") => conduit_std_offers::AUDIO_CONVERT_PCM_MAXIMUM_INPUT_BYTES,
                ("converted", "audio") => {
                    conduit_std_offers::AUDIO_CONVERT_PCM_MAXIMUM_OUTPUT_BYTES
                }
                _ => panic!("unexpected speech fixture Cord"),
            };
            (
                (
                    cord.source_gear_id.clone(),
                    cord.source_port_id.clone(),
                    cord.sink_gear_id.clone(),
                    cord.sink_port_id.clone(),
                ),
                conduit_planner::ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity,
                },
            )
        })
        .collect();
    let plan = conduit_planner::plan_expanded_canonical_with_connection_limits(
        &plot,
        &advertisements,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        conduit_planner::PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: conduit_std_offers::AUDIO_CONVERT_PCM_MAXIMUM_OUTPUT_BYTES,
            authority_grants: &[grant],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &queues,
    )
    .unwrap();

    let report = host
        .run_fragment_to(
            plan.fragments[0].clone(),
            &mut Vec::with_capacity(2_048),
            &mut RecordingTimer { waits: Vec::new() },
        )
        .unwrap();
    assert!(matches!(
        report.observations.last().map(|item| &item.kind),
        Some(ObservationKind::PlanTerminal {
            disposition: TerminalDisposition::Completed
        })
    ));
    let kernel = report.kernel.unwrap();
    let playback = &kernel.playback[0];
    assert_eq!(playback.lifecycle, PlaybackLifecycle::StoppedClosed);
    assert_eq!(playback.metrics.blocks_committed, 3);
    assert_eq!(playback.metrics.frames_committed, 27);
    assert_eq!(playback.metrics.underruns, 0);
    assert_eq!(kernel.post_play_start_allocations, 0);
}

#[test]
fn playback_ingress_refills_before_the_previous_write_completes() {
    use conduit_core::{port_id, ConnectionTrack, PortDirection};
    use conduit_kernel::{scheduler::RemoteIngressOutcome, HostCallDisposition, HostCallOutcome};
    use conduit_planner::{
        default_expanded_placements, plan_expanded_authoring_with_options, ConnectionQueueLimits,
        ForeBoundaryKey, PlanningOptions,
    };
    use conduit_plot::{
        check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    };

    let host = host(FakePlaybackBehavior::Success);
    let hosts = [host.advertisement().clone()];
    let catalog = crate::installed_std::test_catalog();
    let mut startup = catalog.startup_catalog().unwrap();
    startup
        .insert_value_kind_alias("PcmFrames", conduit_audio::AUDIO_PCM_INFO_ID.into())
        .unwrap();
    let source = r#"plot playback_ingress (
 >> pcm: PcmFrames
) {
 speaker: audio/play
 pcm >> speaker.audio
}
"#;
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let authoring =
        expand_canonical_plot_for_authoring(&checked, "playback_ingress", &catalog).unwrap();
    let placements = default_expanded_placements(&authoring.expanded, &hosts).unwrap();
    let maximum = conduit_semantic_catalog::AUDIO_PLAY_ALSA_PCM_BLOCK_BYTES;
    let port = port_id("pcm");
    let boundaries = [(
        ForeBoundaryKey {
            direction: PortDirection::Input,
            front_port_id: port.clone(),
            track: ConnectionTrack::Payload,
        },
        ConnectionQueueLimits {
            item_capacity: 1,
            byte_capacity: maximum,
        },
    )]
    .into_iter()
    .collect();
    let grant = host
        .playback_authority_grant("grant/refilling-playback")
        .unwrap();
    let plan = plan_expanded_authoring_with_options(
        &authoring,
        &hosts,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: maximum,
            authority_grants: &[grant],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundaries,
    )
    .unwrap();
    let mut runtime =
        crate::InstalledRemoteFragment::prepare(&hosts[0], &plan.fragments[0], 1).unwrap();
    let block = |start_frame| {
        let header = conduit_audio::PcmFrameHeader::new(
            conduit_audio::PcmSampleRepresentation::Signed16LittleEndian,
            48_000,
            conduit_audio::PcmChannelLayout::StereoLeftRight,
            256,
            1,
            start_frame,
            false,
        )
        .unwrap();
        let mut encoded = header.encode().to_vec();
        encoded.resize(encoded.len() + 256 * 4, 0);
        encoded
    };
    let first = block(0);
    let second = block(256);

    assert_eq!(
        runtime.admit_local_fore_input(&port, 0, &first).unwrap(),
        RemoteIngressOutcome::Accepted { sequence: 0 }
    );
    runtime.step().unwrap();
    let write = runtime.next_host_request().unwrap();
    assert_eq!(runtime.host_request_view(write).unwrap().input, first);
    assert_eq!(
        runtime.admit_local_fore_input(&port, 1, &second).unwrap(),
        RemoteIngressOutcome::Accepted { sequence: 1 }
    );
    assert_eq!(
        runtime.admit_local_fore_input(&port, 2, &second).unwrap(),
        RemoteIngressOutcome::Full { sequence: 2 }
    );
    runtime.step().unwrap();
    assert!(runtime.next_host_request().is_none());
    assert_eq!(runtime.host_request_view(write).unwrap().input, first);
    runtime
        .complete_host_call(
            write,
            HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output: None,
                failure: None,
            },
        )
        .unwrap();
    runtime.step().unwrap();
    runtime.step().unwrap();
    let next = runtime.next_host_request().unwrap();
    assert_eq!(runtime.host_request_view(next).unwrap().input, second);
}

#[test]
fn discovery_offer_without_independent_authority_refuses_planning() {
    let host = host(FakePlaybackBehavior::Success);
    let error = fragment(&host, false).unwrap_err();
    assert!(error.contains("AuthorityGrantMissing"), "{error}");
}

#[test]
fn cancellation_before_open_never_commits_pcm_and_closes_the_session() {
    let mut host = host(FakePlaybackBehavior::Success);
    let fragment = fragment(&host, true).unwrap();
    let control = RunControl::default();
    control
        .request_stop(RunControlRequestId::new("cancel-before-audio-open").unwrap())
        .unwrap();
    let report = host
        .run_fragment_controlled_to(
            fragment,
            &mut Vec::with_capacity(2_048),
            &mut RecordingTimer { waits: Vec::new() },
            &control,
        )
        .expect("pre-open cancellation remains a successful control operation");
    assert!(matches!(
        report.observations.last().map(|item| &item.kind),
        Some(ObservationKind::PlanTerminal {
            disposition: TerminalDisposition::Cancelled { .. }
        })
    ));
    assert_eq!(report.control_receipts.len(), 1);
    let playback = &report.kernel.unwrap().playback[0];
    assert_eq!(playback.lifecycle, PlaybackLifecycle::StoppedClosed);
    assert_eq!(playback.metrics.blocks_committed, 0);
    assert_eq!(playback.metrics.frames_committed, 0);
}

#[test]
fn busy_open_underrun_provider_loss_and_drain_remain_distinct() {
    for (behavior, expected) in [
        (
            FakePlaybackBehavior::DeviceBusy,
            "BackFailed(Failure { code: HostCallDenied, detail: 71 })",
        ),
        (
            FakePlaybackBehavior::OpenFailure,
            "BackFailed(Failure { code: HostCallFailed, detail: 72 })",
        ),
        (
            FakePlaybackBehavior::UnderrunOnFirstBlock,
            "BackFailed(Failure { code: HostCallFailed, detail: 74 })",
        ),
        (
            FakePlaybackBehavior::ProviderLossOnFirstBlock,
            "BackFailed(Failure { code: HostCallFailed, detail: 75 })",
        ),
        (
            FakePlaybackBehavior::ProviderLossAfterFirstBlock,
            "BackFailed(Failure { code: HostCallFailed, detail: 75 })",
        ),
        (
            FakePlaybackBehavior::ProviderLossOnDrain,
            "BackFailed(Failure { code: HostCallFailed, detail: 75 })",
        ),
        (
            FakePlaybackBehavior::DrainFailure,
            "BackFailed(Failure { code: HostCallFailed, detail: 77 })",
        ),
    ] {
        let mut host = host(behavior);
        let fragment = fragment(&host, true).unwrap();
        let error = host
            .run_fragment_to(
                fragment,
                &mut Vec::with_capacity(2_048),
                &mut RecordingTimer { waits: Vec::new() },
            )
            .unwrap_err();
        assert!(error.contains(expected), "{behavior:?}: {error}");
    }
}

#[test]
fn stale_selection_and_wrong_grant_fail_before_play() {
    let config = StdHostConfig {
        host_id: HostId::from("stale-host"),
        boot_id: BootId::from("current-boot"),
        offer_generation: OfferGeneration(2),
    };
    let stale = HostedPlaybackSelection::deterministic_fake(
        AlsaPlaybackObservation {
            card_index: 0,
            card_id: "FIXTURE".into(),
            card_name: "fixture".into(),
            device: 0,
            device_name: "fixture".into(),
            base_identity: "fixture-base".into(),
        },
        BootId::from("old-boot"),
        config.offer_generation,
        FakePlaybackBehavior::Success,
    );
    assert!(StdHost::new_with_playback(config, StdHostComposition::reference(), stale).is_err());

    let host = host(FakePlaybackBehavior::Success);
    let mut grant = host.playback_authority_grant("grant/wrong").unwrap();
    grant.boot_id = BootId::from("wrong-boot");
    let plot = plot();
    let advertisements = [host.advertisement().clone()];
    let placements = conduit_planner::default_placements(&plot, &advertisements).unwrap();
    let error = conduit_planner::plan_with_authority_grants(
        &plot,
        &advertisements,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        &[grant],
    )
    .unwrap_err();
    assert!(matches!(
        error,
        conduit_planner::PlannerError::AuthorityGrantMissing(_)
    ));
}
