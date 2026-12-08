//! Run an unrelated text Plot while the speech Play owns a pending Host Call.
use conduit_core::{port_id, BaseImplementationId, ConnectionTrack, PortDirection};
use conduit_kernel::scheduler::{RemoteIngressOutcome, SchedulerStatus};
use conduit_planner::{
    default_expanded_placements, plan_expanded_authoring_with_options, ConnectionQueueLimits,
    ForeBoundaryKey, PlanningOptions,
};
use conduit_std_host::StdHost;
use std::collections::BTreeMap;

pub(in crate::commands::pete_std_cognition) fn run(
    host: &mut StdHost,
    speech_play: &str,
    pending_call: &str,
) {
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profile = conduit_plot::ProfileCatalog::new();
    conduit_semantic_catalog::install_text_pipeline_catalogs(&mut startup, &mut profile).unwrap();
    let source = r#"plot independent (
 >> text: Text
 upper: Text >>
) {
 operation: text/upper
 text >> operation.source
 operation.text >> upper
}
"#;
    let checked =
        conduit_plot::check_syntax_document(&conduit_plot::parse_syntax_document(source), &startup)
            .unwrap();
    let authoring =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, "independent", &profile)
            .unwrap();
    let advertisements = [host.advertisement().clone()];
    let placements = default_expanded_placements(&authoring.expanded, &advertisements).unwrap();
    let boundaries = [
        (PortDirection::Input, "text"),
        (PortDirection::Output, "upper"),
    ]
    .into_iter()
    .map(|(direction, port)| {
        (
            ForeBoundaryKey {
                direction,
                front_port_id: port_id(port),
                track: ConnectionTrack::Payload,
            },
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: 64,
            },
        )
    })
    .collect();
    let plan = plan_expanded_authoring_with_options(
        &authoring,
        &advertisements,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 64,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundaries,
    )
    .unwrap();
    let [fragment] = plan.fragments.as_slice() else {
        panic!("expected one independently admitted text fragment");
    };
    let mut play = host.prepare_remote_fragment(fragment).unwrap();
    assert_ne!(play.identity().active_play_id.as_str(), speech_play);
    let track = ConnectionTrack::Payload;
    assert_eq!(
        play.admit_external_fore("text", track, 0, b"independent plot")
            .unwrap(),
        RemoteIngressOutcome::Accepted { sequence: 0 },
    );
    let mut observed = None;
    for _ in 0..64 {
        if let Some(request) = play.next_host_request() {
            assert!(play.complete_portable_host_call(request).unwrap());
        }
        let status = play.step().unwrap();
        if let Some(value) = play.take_external_fore("upper", track).unwrap() {
            assert!(observed.replace(value).is_none());
        }
        if observed.is_some() && matches!(status, SchedulerStatus::Idle | SchedulerStatus::Drained)
        {
            break;
        }
    }
    assert_eq!(observed.unwrap().bytes, b"INDEPENDENT PLOT");
    assert!(matches!(
        play.step().unwrap(),
        SchedulerStatus::Idle | SchedulerStatus::Drained
    ));
    play.cancel().unwrap();
    assert_eq!(play.step().unwrap(), SchedulerStatus::Cancelled);
    println!(
        "Plan {} Play {} completed its text result while speech Play {} awaited {pending_call}",
        fragment.plan_id.as_str(),
        play.identity().active_play_id.as_str(),
        speech_play,
    );
    host.release_remote_fragment(play).unwrap();
}
