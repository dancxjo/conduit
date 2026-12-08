use conduit_body::{
    Body, BodyPlan, BodyPlayIdentity, BodyPlotPlan, BodyWorkset, PreparedBodyFragment, ResidentPlot,
};
use conduit_core::{BaseImplementationId, ConnectionTrack, PortDirection, port_id};
use conduit_planner::{
    ConnectionQueueLimits, ForeBoundaryKey, PlanningOptions, default_expanded_placements,
    plan_expanded_authoring_with_options,
};
use conduit_plot::{
    ProfileCatalog, StartupCatalog, check_syntax_document, expand_canonical_plot_for_authoring,
    parse_syntax_document,
};
use std::{collections::BTreeMap, sync::atomic::Ordering};

#[test]
fn authored_addressed_turn_runs_and_releases_the_funded_member() {
    let mut startup = StartupCatalog::new();
    let mut catalog = ProfileCatalog::new();
    conduit_tongues::install_speech_recognition_catalog(&mut startup, &mut catalog).unwrap();
    let offer = conduit_std_offers::addressed_turn_to_text_std_offer();
    startup
        .insert_value_kind_alias("SpokenMessage", offer.inputs[0].value_kind.clone())
        .unwrap();
    let source = r#"plot addressed (
        >> messages: SpokenMessage...|
        utterances: Text...| >>
    ) {
        address: speech/addressed-turn-to-text(address = "Pete")
        messages >> address.message
        address.text >> utterances
    }"#;
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let plot = expand_canonical_plot_for_authoring(&checked, "addressed", &catalog).unwrap();
    let mut host = checked_address_host();
    assert!(host.advertisement().capabilities.contains(&offer));
    let advertisements = [host.advertisement().clone()];
    let choices = default_expanded_placements(&plot.expanded, &advertisements).unwrap();
    let boundaries = BTreeMap::from(
        [
            (
                PortDirection::Input,
                "messages",
                conduit_tongues::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES as u32,
            ),
            (
                PortDirection::Output,
                "utterances",
                conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES as u32,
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
            connection_byte_capacity: conduit_tongues::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES as u32,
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
        "addressed/born".into(),
    )
    .unwrap();
    let wake = body.wake(1, "addressed/wake".into()).unwrap().1;
    let plan = BodyPlan::seal(&wake, vec![BodyPlotPlan { plot, plan }]).unwrap();
    let play = BodyPlayIdentity::bind(&plan, 1);
    let scope =
        PreparedBodyFragment::prepare_for_host(&wake, &plan, &play, host.advertisement()).unwrap();
    use conduit_plan_lowering::lowering::{
        lower_prepared_body_fragment, prepared_body_fragment_lowering_bytes,
    };
    let placement = &scope.fragment().placements[0];
    let mut values = conduit_kernel::HostedValueStore::new(1, 16, 16).unwrap();
    let probe = crate::allocation_probe::begin();
    let backing = super::addressed_backing_bytes(placement).unwrap();
    let driver = super::prepare(placement, &mut values).unwrap();
    let requested = probe.finish_bytes();
    assert_eq!(driver.allocation_capacity(), backing);
    assert_eq!(requested, backing);

    let probe = crate::allocation_probe::begin();
    let layout = prepared_body_fragment_lowering_bytes(scope).unwrap();
    let _lowered = lower_prepared_body_fragment(scope, layout).unwrap();
    let requested = probe.finish_bytes();
    println!("addressed lowering requested={requested} backing={layout}");
    let memory = host.kernel_resources.image_memory_observer();
    let baseline = memory.load(Ordering::Acquire);
    let probe = crate::allocation_probe::begin();
    let mut admitted = host.prepare_funded_remote_fragment(scope).unwrap();
    let requested = probe.finish_bytes();
    let leased = memory.load(Ordering::Acquire) - baseline;
    assert!(
        requested <= leased,
        "addressed projection requested {requested} against {leased} leased bytes"
    );
    assert!(admitted.identity().has_canonical_id());
    exercise_address(admitted.runtime_mut());
    host.release_remote_fragment(admitted).unwrap();
    assert_eq!(memory.load(Ordering::Acquire), baseline);
}

fn exercise_address(runtime: &mut crate::InstalledRemoteFragment) {
    use conduit_kernel::scheduler::{RemoteIngressOutcome, SchedulerStatus};
    let track = ConnectionTrack::Payload;
    for (sequence, text) in ["Pete is outside.", "Pete, say \"hello\" in Québec."]
        .into_iter()
        .enumerate()
    {
        let message = conduit_tongues::CommittedUserMessage {
            role: "user".into(),
            source: "committed-external-speech".into(),
            text: text.into(),
            turn_identity: format!("fixture/turn/{sequence}"),
        };
        let encoded = conduit_tongues::encode_committed_user_message(&message).unwrap();
        let sequence = sequence as u64;
        assert_eq!(
            runtime
                .admit_external_fore("messages", track, sequence, &encoded)
                .unwrap(),
            RemoteIngressOutcome::Accepted { sequence }
        );
        assert!((0..8).any(|_| runtime.step().unwrap() == SchedulerStatus::Idle));
        let value = runtime.take_external_fore("utterances", track).unwrap();
        if sequence == 0 {
            assert!(value.is_none());
        } else {
            assert_eq!(
                value.unwrap().bytes.as_slice(),
                "say \"hello\" in Québec.".as_bytes()
            );
        }
    }
    runtime.close_external_fore("messages", track).unwrap();
    assert!((0..8).any(|_| runtime.step().unwrap() == SchedulerStatus::Drained));
}

fn checked_address_host() -> crate::StdHost {
    use conduit_host_make::{
        BuildInputs, build_default_host_image, check_host_configuration,
        parse_host_configuration_conduit,
    };
    let source = include_str!("../../../profiles/raspberry-pi-3-tick-workset.host.conduit")
        .replace("raspberry-pi-3-model-b-plus-rev-1.3", "raspberry-pi-5-model-b-rev-1.1-8gb")
        .replace(
            "  limits =",
            "  capability = {kind: \"speech/addressed-turn-to-text\", pinned_implementation: \"std/addressed-turn-to-text@1\"}\n  limits =",
        );
    let catalog = conduit_workspace_make::catalog();
    let packages = conduit_workspace_make::package_set();
    let checked = check_host_configuration(
        parse_host_configuration_conduit(&source).unwrap(),
        &catalog,
        &packages,
    )
    .unwrap();
    let (image, _) = build_default_host_image(
        checked.profile().clone(),
        &catalog,
        &packages,
        &BuildInputs {
            source_identity: "fixture/selected-addressed-speech".into(),
            toolchain_available: true,
        },
    )
    .unwrap();
    crate::StdHost::from_selected_timer_image(
        crate::StdHostConfig {
            host_id: "host/addressed-speech".into(),
            boot_id: "boot/addressed-speech".into(),
            offer_generation: conduit_core::OfferGeneration(1),
        },
        &image,
        &catalog,
    )
    .unwrap()
}
