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
fn authored_pcm_reply_conversion_runs_inside_funded_member() {
    let mut startup = StartupCatalog::new();
    let mut catalog = ProfileCatalog::new();
    conduit_semantic_catalog::install_sound_catalogs(&mut startup, &mut catalog).unwrap();
    let source = r#"plot conversion (
        >> pcm: PcmReplyEvent...|
        converted: PcmReplyEvent...| >>
    ) {
        convert: audio/convert-pcm-replies(output-sample-rate-hz = 48000, output-channel-layout = "stereo-left-right", maximum-blocks = 32, maximum-audio-millis = 2000)
        pcm >> convert.audio
        convert.converted >> converted
    }"#;
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let plot = expand_canonical_plot_for_authoring(&checked, "conversion", &catalog).unwrap();
    let mut host = crate::StdHost::new();
    host.advertisement
        .capabilities
        .push(conduit_std_offers::audio_convert_pcm_reply_offer());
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
                conduit_std_offers::RYAN_REPLY_PCM_BLOCK_BYTES,
            ),
            (
                PortDirection::Output,
                "converted",
                conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_OUTPUT_BYTES,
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
            connection_byte_capacity: conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_OUTPUT_BYTES,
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
    use conduit_audio::{PcmChannelLayout, PcmFrameHeader, PcmReplyEvent, PcmSampleRepresentation};
    use conduit_kernel::scheduler::SchedulerStatus;

    let mut sequence = 0;
    let mut event = [0; conduit_std_offers::RYAN_REPLY_PCM_BLOCK_BYTES as usize];
    for reply in 0..2 {
        let mut position = 0;
        for block in 0..8 {
            let frame = PcmFrameHeader::new(
                PcmSampleRepresentation::Signed16LittleEndian,
                22_050,
                PcmChannelLayout::Mono,
                100,
                7,
                block * 100,
                false,
            )
            .unwrap()
            .encode_frame(&[0; 200])
            .unwrap();
            let length = PcmReplyEvent::Frame {
                reply,
                encoded: &frame,
            }
            .encode_into(&mut event)
            .unwrap();
            deliver_event(runtime, sequence, &event[..length], |converted| {
                let PcmReplyEvent::Frame {
                    reply: actual,
                    encoded,
                } = PcmReplyEvent::decode(converted).unwrap()
                else {
                    panic!("expected converted reply frame");
                };
                assert_eq!(actual, reply);
                let (header, _) = PcmFrameHeader::decode_frame(encoded).unwrap();
                assert_eq!(header.start_frame, position);
                assert_eq!(header.sample_rate_hz, 48_000);
                assert_eq!(header.layout, PcmChannelLayout::StereoLeftRight);
                position += u64::from(header.frame_count);
            });
            sequence += 1;
        }
        assert_eq!(position, (800u64 * 48_000).div_ceil(22_050));
        let length = PcmReplyEvent::Completed { reply }
            .encode_into(&mut event)
            .unwrap();
        deliver_event(runtime, sequence, &event[..length], |converted| {
            assert_eq!(
                PcmReplyEvent::decode(converted),
                Ok(PcmReplyEvent::Completed { reply })
            );
        });
        sequence += 1;
    }
    runtime.close_local_fore_input(&port_id("pcm")).unwrap();
    assert!((0..8).any(|_| runtime.step().unwrap() == SchedulerStatus::Drained));
}

fn deliver_event(
    runtime: &mut crate::InstalledRemoteFragment,
    sequence: u64,
    input: &[u8],
    mut check: impl FnMut(&[u8]),
) {
    use conduit_kernel::scheduler::{RemoteIngressOutcome, SchedulerStatus};

    assert_eq!(
        runtime
            .admit_local_fore_input(&port_id("pcm"), sequence, input)
            .unwrap(),
        RemoteIngressOutcome::Accepted { sequence },
    );
    let mut withheld = None;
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
                |_, actual, bytes| {
                    assert_eq!(actual, sequence);
                    let Some(original) = &withheld else {
                        withheld = Some(bytes.to_vec());
                        return false;
                    };
                    assert_eq!(bytes, original.as_slice());
                    check(bytes);
                    outputs += 1;
                    true
                },
            )
            .unwrap();
        status == SchedulerStatus::Idle && outputs == 1
    }));
    assert_eq!(outputs, 1);
}
