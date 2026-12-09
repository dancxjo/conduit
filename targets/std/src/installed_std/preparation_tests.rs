//! Real installed-operation preparation; this is not body-wide execution proof.
use super::*;
use conduit_plan_lowering::fragment_set::{lower_local_fragment_set, FragmentSetBounds};
use conduit_plan_lowering::lowering::FIXED_KERNEL_STORAGE_PROFILE;
use conduit_plot::{
    check_syntax_document, expand_canonical_plot, parse_syntax_document, ProfileCatalog,
    StartupCatalog,
};

fn bounds() -> FragmentSetBounds {
    FragmentSetBounds {
        fragments: 2,
        nodes: 4,
        cords: 2,
        queue_slots: 16,
        value_bytes: 1024,
        sign_items: 1024,
        sign_bytes: 65536,
    }
}

fn plans() -> [conduit_core::Plan; 2] {
    plans_on(&crate::StdHost::new())
}

fn plans_on(host: &crate::StdHost) -> [conduit_core::Plan; 2] {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    conduit_time::install_time_every_catalog(&mut startup, &mut profile).unwrap();
    conduit_semantic_catalog::install_tick_face_catalog(&mut startup, &mut profile).unwrap();
    let source = include_str!("../../../../plots/clock/main.conduit");
    [source.to_string(), source.replace("1s", "2s")].map(|source| {
        let checked = check_syntax_document(&parse_syntax_document(&source), &startup).unwrap();
        let expanded = expand_canonical_plot(&checked, "clock-demo", &profile).unwrap();
        host.plan_expanded_local(&expanded).unwrap()
    })
}

#[test]
fn real_partition_operations_use_global_slots_and_original_placement_identity() {
    let plans = plans();
    let fragments = [&plans[0].fragments[0], &plans[1].fragments[0]];
    let lowered =
        lower_local_fragment_set(&fragments, FIXED_KERNEL_STORAGE_PROFILE, bounds()).unwrap();
    let mut values = HostedValueStore::new(32, 64, 2048).unwrap();
    for (index, fragment) in fragments.iter().enumerate() {
        let play = conduit_core::bind_active_play(
            &fragment.plan_id,
            &fragment.host_id,
            &fragment.boot_id,
            1,
        );
        let drivers = prepare_operations(
            fragment,
            &lowered.partitions[index],
            &mut values,
            &play,
            None,
            None,
        )
        .unwrap();
        let offset = index * 2;
        assert!(matches!(&drivers[offset], InstalledBack::Tick(_)));
        assert!(matches!(&drivers[offset + 1], InstalledBack::TickFace(_)));
        for (slot, driver) in drivers.iter().enumerate() {
            if slot < offset || slot >= offset + 2 {
                assert!(matches!(driver, InstalledBack::Inactive));
            }
        }
    }
}

#[test]
fn two_real_clock_partitions_remain_live_then_stop_through_the_shared_kernel_installation() {
    use crate::installed_std::kernel_preparation::KernelTables;
    use conduit_kernel::scheduler::SchedulerStatus;
    use conduit_kernel::{HostCallDisposition, HostCallOutcome, HostedSignLog};

    let plans = plans();
    let snapshot = plans.clone();
    let fragments = [&plans[0].fragments[0], &plans[1].fragments[0]];
    let lowered =
        lower_local_fragment_set(&fragments, FIXED_KERNEL_STORAGE_PROFILE, bounds()).unwrap();
    let mut values = HostedValueStore::new(32, 64, 2048).unwrap();
    let mut drivers = core::array::from_fn(|_| InstalledBack::inactive());
    for (fragment, partition) in fragments.iter().zip(&lowered.partitions) {
        assert!(partition.states.is_empty());
        for node in &partition.nodes {
            // Initialization of ordinary operations does not create independent
            // per-Plot Plays or forge a constituent ActivePlayIdentity.
            let operation =
                prepare_ordinary_operation(fragment, &node.placement_id, &mut values).unwrap();
            drivers[usize::from(node.node.0)] = operation;
        }
    }
    let partitions: Vec<_> = lowered.partitions.iter().collect();
    let mut kernel = KernelTables::prepare(&partitions)
        .unwrap()
        .install(
            drivers,
            values,
            HostedSignLog::new(
                1024,
                1024 * core::mem::size_of::<conduit_kernel::KernelEvent>() as u32,
            )
            .unwrap(),
        )
        .unwrap();
    let mut ticks = [Vec::with_capacity(6), Vec::with_capacity(6)];
    let mut output = Vec::with_capacity(256);
    let mut waits = [0; 2];
    let mut drained = false;
    // Deterministic Host Call completions, not wall-clock or OS proof.
    // All operation state machines and scheduling are the installed production path.
    for _ in 0..256 {
        while let Some(request) = kernel.next_host_request() {
            let partition = lowered
                .partitions
                .iter()
                .position(|partition| {
                    partition
                        .identity
                        .placement_for_node(request.node)
                        .is_some()
                })
                .unwrap();
            let operation = lowered.partitions[partition]
                .host_calls
                .iter()
                .find(|op| op.node == request.node && op.call == request.call)
                .unwrap();
            if operation.contract_id == conduit_core::wait_host_call_requirement().contract_id {
                waits[partition] += 1;
            } else {
                assert_eq!(
                    operation.target_kind,
                    Some(conduit_core::kind_id(conduit_std_offers::TICK_FACE_TARGET,))
                );
                ticks[partition].push(
                    conduit_time::decode_tick(kernel.host_value(request.input.value).unwrap())
                        .unwrap(),
                );
                assert!(crate::installed_std::simple_face_host::present(
                    operation.target_kind.as_ref(),
                    kernel.host_value(request.input.value).unwrap(),
                    &mut output,
                )
                .unwrap());
            }
            kernel
                .complete_host_call(
                    request.node,
                    request.request,
                    HostCallOutcome {
                        disposition: HostCallDisposition::Completed,
                        output: None,
                        failure: None,
                    },
                )
                .unwrap();
        }
        drained = kernel.step().unwrap() == SchedulerStatus::Drained;
        if ticks.iter().all(|partition| partition.len() >= 6) {
            break;
        }
    }
    assert!(!drained, "standing clock partitions must remain live");
    assert_eq!(ticks, [vec![0, 1, 2, 3, 4, 5], vec![0, 1, 2, 3, 4, 5]]);
    assert_eq!(waits, [10, 10]);
    kernel.cancel().unwrap();
    assert!(matches!(kernel.try_retire(), Ok(retired) if retired.cancelled));
    let output = String::from_utf8(output).unwrap();
    for sequence in 0..6 {
        let expected = format!("tick sequence={sequence}");
        assert_eq!(output.lines().filter(|line| *line == expected).count(), 2);
    }
    assert_eq!(plans, snapshot);
    let result = KernelTables::prepare(&[partitions[0], partitions[0]]);
    assert!(matches!(result, Err(reason) if reason.contains("disjoint")));
}

#[test]
fn wrong_partition_and_out_of_range_nodes_refuse_before_value_preparation() {
    let plans = plans();
    let fragment = &plans[0].fragments[0];
    let mut lowered = lower_fragment_with_continuity(fragment, false).unwrap();
    let play =
        conduit_core::bind_active_play(&fragment.plan_id, &fragment.host_id, &fragment.boot_id, 1);
    let mut values = HostedValueStore::new(32, 64, 2048).unwrap();
    let result = prepare_operations(
        &plans[1].fragments[0],
        &lowered,
        &mut values,
        &play,
        None,
        None,
    );
    assert!(matches!(result, Err(reason) if reason.contains("exact partition")));
    // A body-wide Play or any unrelated Play cannot be relabeled as this
    // constituent Plan merely by copying its plan/Host/Boot fields.
    let mut relabeled = play.clone();
    relabeled.active_play_id = conduit_core::bind_active_play(
        &plans[1].plan_id,
        &fragment.host_id,
        &fragment.boot_id,
        play.play_sequence,
    )
    .active_play_id;
    let result = prepare_operations(fragment, &lowered, &mut values, &relabeled, None, None);
    assert!(matches!(result, Err(reason) if reason.contains("exact partition")));
    lowered.nodes[0].node.0 = MAX_NODES as u16;
    let result = prepare_operations(fragment, &lowered, &mut values, &play, None, None);
    assert!(matches!(result, Err(reason) if reason.contains("driver capacity")));
    lowered.nodes[0].node = lowered.nodes[1].node;
    let result = prepare_operations(fragment, &lowered, &mut values, &play, None, None);
    assert!(matches!(result, Err(reason) if reason.contains("duplicate")));
}

#[test]
fn remote_driver_footprint_matches_recurring_and_finite_tick_preparation() {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    conduit_time::install_tick_catalog(&mut startup, &mut profile).unwrap();
    conduit_time::install_time_every_catalog(&mut startup, &mut profile).unwrap();
    conduit_semantic_catalog::install_tick_face_catalog(&mut startup, &mut profile).unwrap();
    let host = crate::StdHost::new();
    let recurring = include_str!("../../../../plots/clock/main.conduit");
    let finite = recurring.replace("time/every(1s)", "time/tick(count = 2, period-ms = 1000)");
    for source in [recurring, &finite] {
        let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
        let expanded = expand_canonical_plot(&checked, "clock-demo", &profile).unwrap();
        let plan = host.plan_expanded_local(&expanded).unwrap();
        let fragment = &plan.fragments[0];
        let lowered = conduit_plan_lowering::lowering::lower_plan_fragment(fragment).unwrap();
        let play = conduit_core::bind_active_play(
            &fragment.plan_id,
            &fragment.host_id,
            &fragment.boot_id,
            1,
        );
        let mut values = HostedValueStore::new(32, 64, 2048).unwrap();
        let probe = crate::allocation_probe::begin();
        let expected = ordinary_driver_preparation_bytes(fragment).unwrap();
        assert_eq!(probe.finish_bytes(), 0);
        let probe = crate::allocation_probe::begin();
        let _drivers =
            prepare_operations(fragment, &lowered, &mut values, &play, None, None).unwrap();
        assert_eq!(probe.finish_bytes(), expected);
    }
}

#[test]
fn owner_and_member_commit_and_release_exact_assignments_in_one_body_play() {
    use crate::body_execution::CommittedBodyStartup;
    use conduit_body::{
        Body, BodyBiographyEvidence, BodyMembership, BodyPlan, BodyPlotPlan, BodyWorkset,
        ResidentPlot,
    };

    let mut owner = crate::StdHost::new();
    let mut member = crate::StdHost::new_with_config(crate::StdHostConfig {
        host_id: "assignment-member".into(),
        boot_id: "assignment-member-boot".into(),
        offer_generation: conduit_core::OfferGeneration(1),
    });
    let [one, two] = plans_on(&owner);
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    conduit_time::install_time_every_catalog(&mut startup, &mut profile).unwrap();
    conduit_semantic_catalog::install_tick_face_catalog(&mut startup, &mut profile).unwrap();
    let source = include_str!("../../../../plots/clock/main.conduit").replace("1s", "3s");
    let checked = check_syntax_document(&parse_syntax_document(&source), &startup).unwrap();
    let expanded = expand_canonical_plot(&checked, "clock-demo", &profile).unwrap();
    let three = member.plan_expanded_local(&expanded).unwrap();
    let plots = [one, two, three].map(|plan| BodyPlotPlan {
        plot: ResidentPlot::new(
            plan.source_document_id.clone(),
            plan.checked_plot_id.clone(),
        ),
        plan,
    });
    let body = Body::born_with_plots(
        BodyWorkset::from_plots(plots.iter().map(|entry| entry.plot.clone())).unwrap(),
        1,
        "born".into(),
    )
    .unwrap();
    let (awake, wake) = body.wake(1, "woke".into()).unwrap();
    let plan = BodyPlan::seal(&wake, plots.into()).unwrap();
    let provisional = owner.prospective_body_play(&wake, &plan).unwrap();
    let mut prepared = owner
        .prepare_owner_fragments(&wake, &plan, &mut crate::ThreadTimer)
        .unwrap();
    let play = owner.prospective_body_play(&wake, &plan).unwrap();
    assert_eq!(play.play_sequence, provisional.play_sequence + 2);
    let advertisement = owner.advertisement().clone();
    let receipt = prepared.receipt();
    assert_eq!(receipt.global_play, play);
    assert_eq!(receipt.host_id, advertisement.host_id);
    assert_eq!(receipt.boot_id, advertisement.boot_id);
    assert_eq!(receipt.offer_generation, advertisement.offer_generation);
    assert_eq!(receipt.fragments.len(), 2);
    for fragment in plan
        .plots
        .iter()
        .flat_map(|entry| &entry.plan.fragments)
        .filter(|fragment| fragment.host_id == advertisement.host_id)
    {
        let admitted = prepared.fragment(&fragment.fragment_id).unwrap();
        assert_eq!(admitted.identity().plan_id, fragment.plan_id);
    }

    let mut member_prepared = member
        .prepare_member_fragments(&wake, &plan, &play, None, &mut crate::ThreadTimer)
        .unwrap();
    let member_advertisement = member.advertisement().clone();
    assert_eq!(member_prepared.receipt().fragments.len(), 1);
    assert!(owner
        .acknowledge_member_fragment_preparations(&wake, &plan, &[(&advertisement, receipt)])
        .is_err());
    let (started_play, started) = owner
        .acknowledge_member_fragment_preparations(
            &wake,
            &plan,
            &[
                (&advertisement, receipt),
                (&member_advertisement, member_prepared.receipt()),
            ],
        )
        .unwrap();
    assert_eq!(started_play, play);
    let membership = BodyMembership::new(body.body_id.clone()).unwrap();
    let mut history =
        BodyBiographyEvidence::born(body, membership, "owner-assignment".into()).unwrap();
    let next = history.records.last().unwrap().sequence + 1;
    history.append_wake(awake, started, next).unwrap();
    let startup = CommittedBodyStartup::from_retained(&history, &plan, &play).unwrap();
    let mut active = owner
        .commit_member_fragment_preparation(&mut prepared, &plan, &startup)
        .unwrap();
    let mut member_active = member
        .commit_member_fragment_preparation(&mut member_prepared, &plan, &startup)
        .unwrap();
    assert_eq!(active.len(), 2);
    assert_eq!(member_active.len(), 1);
    assert!(owner
        .commit_member_fragment_preparation(&mut prepared, &plan, &startup)
        .is_err());
    owner
        .release_committed_member_fragments(&mut active)
        .unwrap();
    member
        .release_committed_member_fragments(&mut member_active)
        .unwrap();
    assert!(active.is_empty());
    assert!(member_active.is_empty());

    let next_play = owner.prospective_body_play(&wake, &plan).unwrap();
    assert_ne!(next_play, play);
    let mut next = owner
        .prepare_owner_fragments(&wake, &plan, &mut crate::ThreadTimer)
        .unwrap();
    assert_eq!(next.receipt().fragments.len(), 2);
    assert_eq!(
        next.receipt().global_play.play_sequence,
        next_play.play_sequence + 2
    );
    owner
        .release_member_fragment_preparation(&mut next)
        .unwrap();
}

#[test]
fn fixed_pcm_capacity_rejects_permanent_pressure_before_preparation() {
    use conduit_core::{ConnectionTrack, PlannedForePort, PortDirection};

    let mut fragment = plans()[0].fragments[0].clone();
    let placement = fragment.placements[0].clone();
    let cord = &mut fragment.connections[0];
    cord.source_placement_id = placement.placement_id.clone();
    cord.source_port_id = "pcm".into();
    cord.track = ConnectionTrack::Payload;
    cord.byte_capacity = conduit_std_offers::MICROPHONE_PCM_BLOCK_BYTES - 1;
    let check = |fragment: &PlanFragment| {
        super::super::microphone_pcm_back::validate_output_capacity(fragment, &placement)
    };
    assert!(check(&fragment).unwrap_err().contains("PCM Cord"));
    fragment.connections[0].byte_capacity += 1;
    check(&fragment).unwrap();

    fragment.fore_ports.push(PlannedForePort {
        front_port_id: "capture".into(),
        direction: PortDirection::Output,
        placement_id: placement.placement_id.clone(),
        gear_port_id: "pcm".into(),
        value_kind: conduit_core::kind_id(conduit_audio::AUDIO_PCM_INFO_ID),
        value_contract: None,
        abnormal_kind: None,
        track: ConnectionTrack::Payload,
        temporal: conduit_core::PortTemporal::Flow { closes: true },
        pressure_policy: Default::default(),
        item_capacity: 1,
        byte_capacity: conduit_std_offers::MICROPHONE_PCM_BLOCK_BYTES - 1,
        selected_line: None,
    });
    assert!(check(&fragment).unwrap_err().contains("PCM Fore"));
    fragment.fore_ports.last_mut().unwrap().byte_capacity += 1;
    check(&fragment).unwrap();
}
