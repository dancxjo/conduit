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
fn authored_pcm_conversion_runs_inside_funded_member() {
    let mut startup = StartupCatalog::new();
    let mut catalog = ProfileCatalog::new();
    conduit_semantic_catalog::install_sound_catalogs(&mut startup, &mut catalog).unwrap();
    startup
        .insert_value_kind_alias("PcmFrames", conduit_audio::AUDIO_PCM_INFO_ID.into())
        .unwrap();
    let source = r#"plot conversion (
        >> pcm: PcmFrames...|
        converted: PcmFrames...| >>
    ) {
        convert: audio/convert-pcm-profile(output-sample-rate-hz = 48000, output-channel-layout = "stereo-left-right", maximum-blocks = 32, maximum-audio-millis = 2000)
        pcm >> convert.audio
        convert.converted >> converted
    }"#;
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let plot = expand_canonical_plot_for_authoring(&checked, "conversion", &catalog).unwrap();
    let mut host = crate::StdHost::new();
    host.advertisement
        .capabilities
        .push(conduit_std_offers::audio_convert_pcm_profile_offer());
    crate::normalize_capability_offers(&mut host.advertisement.capabilities).unwrap();
    host.kernel_resources = host
        .kernel_resources
        .replacement_for(&host.advertisement)
        .unwrap();
    let advertisements = [host.advertisement().clone()];
    let choices = default_expanded_placements(&plot.expanded, &advertisements).unwrap();
    let boundaries = BTreeMap::from(
        [
            (
                PortDirection::Input,
                "pcm",
                conduit_std_offers::AUDIO_CONVERT_PCM_MAXIMUM_INPUT_BYTES,
            ),
            (
                PortDirection::Output,
                "converted",
                conduit_std_offers::AUDIO_CONVERT_PCM_MAXIMUM_OUTPUT_BYTES,
            ),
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
            connection_byte_capacity: conduit_std_offers::AUDIO_CONVERT_PCM_MAXIMUM_OUTPUT_BYTES,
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
        "conversion/born".into(),
    )
    .unwrap();
    let wake = body.wake(1, "conversion/wake".into()).unwrap().1;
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
        "conversion requested {requested} against {leased} leased bytes"
    );
    assert!(admitted.identity().has_canonical_id());
    exercise_pcm(admitted.runtime_mut());
    host.release_remote_fragment(admitted).unwrap();
    assert_eq!(memory.load(Ordering::Acquire), baseline);
}

fn exercise_pcm(runtime: &mut crate::InstalledRemoteFragment) {
    use conduit_audio::{PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation};
    use conduit_kernel::scheduler::{RemoteIngressOutcome, SchedulerStatus};

    let mut position = 0;
    for sequence in 0..16 {
        let frame = PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            22_050,
            PcmChannelLayout::Mono,
            100,
            7,
            sequence * 100,
            false,
        )
        .unwrap()
        .encode_frame(&[0; 200])
        .unwrap();
        assert_eq!(
            runtime
                .admit_local_fore_input(&port_id("pcm"), sequence, &frame)
                .unwrap(),
            RemoteIngressOutcome::Accepted { sequence },
        );
        let mut outputs = 0;
        assert!((0..8).any(|_| {
            let status = runtime.step().unwrap();
            if let Some(request) = runtime.next_host_request() {
                assert!(runtime.complete_pcm_conversion_host_call(request).unwrap());
                return false;
            }
            runtime
                .deliver_local_fore(
                    &port_id("converted"),
                    ConnectionTrack::Payload,
                    |_, _, bytes| {
                        let (header, _) = PcmFrameHeader::decode_frame(bytes).unwrap();
                        assert_eq!(header.start_frame, position);
                        position += u64::from(header.frame_count);
                        outputs += 1;
                        true
                    },
                )
                .unwrap();
            status == SchedulerStatus::Idle
        }));
        assert_eq!(outputs, 1);
    }
    assert_eq!(position, (1_600u64 * 48_000).div_ceil(22_050));
    runtime.close_local_fore_input(&port_id("pcm")).unwrap();
    assert!((0..8).any(|_| runtime.step().unwrap() == SchedulerStatus::Drained));
}
