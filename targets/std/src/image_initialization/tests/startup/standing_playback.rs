use super::*;
use conduit_audio::{PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation};
use conduit_core::{port_id, ConnectionTrack, PortDirection};
use conduit_kernel::scheduler::{RemoteIngressOutcome, SchedulerStatus};
use std::{collections::BTreeMap, sync::atomic::Ordering};

#[test]
fn funded_standing_playback_executes_and_releases_selected_speaker() {
    let (mut host, selected) = standing_speaker();
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profiles = conduit_plot::ProfileCatalog::new();
    conduit_semantic_catalog::install_sound_catalogs(&mut startup, &mut profiles).unwrap();
    let document = conduit_plot::parse_syntax_document(
        "plot standing (\n >> pcm: PcmFrames...|\n) {\n speaker: audio/continuous-play\n pcm >> speaker.audio\n}\n",
    );
    let checked = conduit_plot::check_syntax_document(&document, &startup).unwrap();
    let expanded =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, "standing", &profiles).unwrap();
    let hosts = [host.advertisement().clone()];
    let choices = conduit_planner::default_expanded_placements(&expanded.expanded, &hosts).unwrap();
    let grant = host
        .continuous_playback_authority_grant("grant/funded-speaker-test")
        .unwrap();
    let track = ConnectionTrack::Payload;
    let boundary = BTreeMap::from([(
        conduit_planner::ForeBoundaryKey {
            direction: PortDirection::Input,
            front_port_id: port_id("pcm"),
            track,
        },
        conduit_planner::ConnectionQueueLimits {
            item_capacity: 1,
            byte_capacity: conduit_semantic_catalog::AUDIO_PLAY_ALSA_PCM_BLOCK_BYTES,
        },
    )]);
    let plan = conduit_planner::plan_expanded_authoring_with_options(
        &expanded,
        &hosts,
        &choices,
        &["conduit.base/local@1".into()],
        conduit_planner::PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: conduit_semantic_catalog::AUDIO_PLAY_ALSA_PCM_BLOCK_BYTES,
            authority_grants: &[grant],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundary,
    )
    .unwrap();
    let host_id = &hosts[0].host_id;
    let plan = conduit_planner::seal_exact_plan_with_selected_realizations(
        plan,
        &hosts,
        &[selected
            .continuous_realization_advertisement(host_id.clone())
            .unwrap()],
        &[selected.resource_observation(host_id.clone(), "sign/funded-speaker-ready".into())],
    )
    .unwrap();

    let plot = ResidentPlot::new(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
    );
    let body = Body::born_with_plots(
        BodyWorkset::from_plots([plot.clone()]).unwrap(),
        1,
        "speaker/born".into(),
    )
    .unwrap();
    let wake = body.wake(1, "speaker/wake".into()).unwrap().1;
    let plan = BodyPlan::seal(&wake, vec![BodyPlotPlan { plot, plan }]).unwrap();
    let identity = BodyPlayIdentity::bind(&plan, 1);
    let scope =
        PreparedBodyFragment::prepare_for_host(&wake, &plan, &identity, host.advertisement())
            .unwrap();
    let meter = host.kernel_resources.image_memory_observer();
    let baseline = meter.load(Ordering::Acquire);
    let probe = crate::allocation_probe::begin();
    let mut play = host.prepare_funded_remote_fragment(scope).unwrap();
    let requested = probe.finish_bytes();
    let leased = meter.load(Ordering::Acquire) - baseline;
    assert!(
        requested <= leased,
        "standing speaker requests {requested} against {leased} leased"
    );

    let frame = PcmFrameHeader::new(
        PcmSampleRepresentation::Signed16LittleEndian,
        crate::hosted_audio::SAMPLE_RATE_HZ,
        PcmChannelLayout::StereoLeftRight,
        16,
        crate::hosted_audio::SOURCE_CLOCK_ID,
        0,
        false,
    )
    .unwrap()
    .encode_frame(&[1; 64])
    .unwrap();
    assert_eq!(
        play.runtime_mut()
            .admit_external_fore("pcm", track, 0, &frame)
            .unwrap(),
        RemoteIngressOutcome::Accepted { sequence: 0 },
    );
    play.runtime_mut()
        .close_external_fore("pcm", track)
        .unwrap();
    assert!((0..32).any(|_| {
        let status = play.step().unwrap();
        if let Some(request) = play.next_host_request() {
            assert!(play
                .runtime_mut()
                .complete_playback_host_call(request)
                .unwrap());
        }
        status == SchedulerStatus::Drained
    }));
    let (_, report) = play.playback_reports().next().unwrap();
    assert_eq!(report.metrics.frames_committed, 16);
    assert_eq!(
        report.lifecycle,
        crate::hosted_audio::PlaybackLifecycle::StoppedClosed
    );
    host.release_remote_fragment(play).unwrap();
    assert_eq!(meter.load(Ordering::Acquire), baseline);
    assert!(host.kernel_resources.is_idle());
}
