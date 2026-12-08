use conduit_body::{
    Body, BodyPlan, BodyPlayIdentity, BodyPlotPlan, BodyWorkset, PreparedBodyFragment, ResidentPlot,
};
use conduit_core::{port_id, BaseImplementationId, ConnectionTrack, PortDirection};
use conduit_planner::{
    default_expanded_placements, plan_expanded_authoring_with_options, ConnectionQueueLimits,
    ForeBoundaryKey, PlanningOptions,
};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ProfileCatalog, StartupCatalog,
};
use std::{collections::BTreeMap, sync::atomic::Ordering};

#[test]
fn authored_endpoint_runs_and_releases_the_funded_member() {
    let mut startup = StartupCatalog::new();
    let mut catalog = ProfileCatalog::new();
    conduit_tongues::install_speech_recognition_catalog(&mut startup, &mut catalog).unwrap();
    startup
        .insert_value_kind_alias("PcmClip", conduit_audio::AUDIO_PCM_CLIP_INFO_ID.into())
        .unwrap();
    startup
        .insert_value_kind_alias("PcmFrames", conduit_audio::AUDIO_PCM_INFO_ID.into())
        .unwrap();
    let source = r#"plot endpoint (
        >> pcm: PcmFrames...|
        clips: PcmClip...| >>
    ) {
        detect: speech/endpoint-windows
        pcm >> detect.frames
        detect.clip >> clips
    }"#;
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let plot = expand_canonical_plot_for_authoring(&checked, "endpoint", &catalog).unwrap();
    let mut host = crate::StdHost::new();
    host.install_fixture_speech_endpoint().unwrap();
    let advertisements = [host.advertisement().clone()];
    let choices = default_expanded_placements(&plot.expanded, &advertisements).unwrap();
    let boundaries = BTreeMap::from(
        [
            (PortDirection::Input, "pcm", 669),
            (PortDirection::Output, "clips", super::CLIP_BYTES as u32),
        ]
        .map(|(direction, port, byte_capacity)| {
            (
                ForeBoundaryKey {
                    direction,
                    front_port_id: port_id(port),
                    track: ConnectionTrack::Payload,
                },
                ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity,
                },
            )
        }),
    );
    let plan = plan_expanded_authoring_with_options(
        &plot,
        &advertisements,
        &choices,
        &[BaseImplementationId::from("conduit.base/local@1")],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: super::CLIP_BYTES as u32,
            authority_grants: &[],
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
        "endpoint/born".into(),
    )
    .unwrap();
    let wake = body.wake(1, "endpoint/wake".into()).unwrap().1;
    let plan = BodyPlan::seal(&wake, vec![BodyPlotPlan { plot, plan }]).unwrap();
    let play = BodyPlayIdentity::bind(&plan, 1);
    host.kernel_resources
        .bind_image_bounds(&crate::kernel_preparation::image_test_fixture::bounds())
        .unwrap();
    let scope =
        PreparedBodyFragment::prepare_for_host(&wake, &plan, &play, host.advertisement()).unwrap();
    let memory = host.kernel_resources.image_memory_observer();
    let baseline = memory.load(Ordering::Acquire);
    let probe = crate::allocation_probe::begin();
    let mut admitted = host.prepare_funded_remote_fragment(scope).unwrap();
    let requested = probe.finish_bytes();
    let leased = memory.load(Ordering::Acquire) - baseline;
    assert!(
        requested <= leased,
        "endpoint requested {requested} against {leased} leased bytes"
    );
    assert!(admitted.identity().has_canonical_id());
    exercise_pcm(admitted.runtime_mut());
    host.release_remote_fragment(admitted).unwrap();
    assert_eq!(memory.load(Ordering::Acquire), baseline);
}

fn exercise_pcm(runtime: &mut crate::InstalledRemoteFragment) {
    use conduit_audio::{PcmChannelLayout, PcmClipView, PcmFrameHeader, PcmSampleRepresentation};
    use conduit_kernel::{
        scheduler::{RemoteIngressOutcome, SchedulerStatus},
        SignQuery,
    };
    let spoken = [40..65, 165..190];
    let mut clips = Vec::new();
    let capacity = runtime.kernel_signs().allocation_capacity();
    for sequence in 0..270 {
        let sample = if spoken.iter().any(|span| span.contains(&sequence)) {
            16
        } else {
            0
        };
        let frame = PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            16_000,
            PcmChannelLayout::Mono,
            160,
            5,
            sequence * 160,
            false,
        )
        .unwrap()
        .encode_frame(&[sample; 320])
        .unwrap();
        assert_eq!(
            runtime
                .admit_rolling_local_pcm_fore("pcm", sequence, &frame)
                .unwrap(),
            RemoteIngressOutcome::Accepted { sequence },
        );
        assert!((0..8).any(|_| {
            let status = runtime.step().unwrap();
            if let Some(value) = runtime
                .take_external_fore("clips", ConnectionTrack::Payload)
                .unwrap()
            {
                let clip = PcmClipView::decode(&value.bytes).unwrap();
                let first = clip.frames().next().unwrap().header;
                clips.push((first.start_frame(), clip.frame_count()));
            }
            status == SchedulerStatus::Idle
        }));
        assert_eq!(runtime.retire_settled_local_pcm_fore("pcm").unwrap(), 1);
    }
    runtime.close_rolling_local_pcm_fore("pcm").unwrap();
    assert!((0..8).any(|_| runtime.step().unwrap() == SchedulerStatus::Drained));
    assert_eq!(clips, [(3_200, 20_000), (23_200, 20_000)]);
    assert_eq!(runtime.kernel_signs().allocation_capacity(), capacity);
    assert!(runtime
        .kernel_signs()
        .contains_kind(conduit_kernel::KernelEventKind::RemoteInputClosed));
    assert!(runtime.kernel_signs().retention_gap().unwrap().entries >= 270);
}
