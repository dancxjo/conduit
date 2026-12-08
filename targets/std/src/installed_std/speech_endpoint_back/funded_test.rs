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
fn authored_endpoint_prepares_and_releases_the_funded_member() {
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
    let admitted = host.prepare_funded_remote_fragment(scope).unwrap();
    let requested = probe.finish_bytes();
    let leased = memory.load(Ordering::Acquire) - baseline;
    assert!(
        requested <= leased,
        "endpoint requested {requested} against {leased} leased bytes"
    );
    assert!(admitted.identity().has_canonical_id());
    host.release_remote_fragment(admitted).unwrap();
    assert_eq!(memory.load(Ordering::Acquire), baseline);
}
