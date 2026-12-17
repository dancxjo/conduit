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
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    conduit_time::install_time_every_catalog(&mut startup, &mut profile).unwrap();
    conduit_semantic_catalog::install_tick_face_catalog(&mut startup, &mut profile).unwrap();
    let host = crate::StdHost::new();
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
fn endpoint_fragment_funds_exact_driver_backing_before_preparation() {
    use conduit_core::{port_id, ConnectionTrack, PortDirection};
    use conduit_planner::{ConnectionQueueLimits, ForeBoundaryKey, PlanningOptions};
    use std::collections::BTreeMap;

    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    conduit_tongues::install_speech_recognition_catalog(&mut startup, &mut profile).unwrap();
    startup
        .insert_value_kind_alias("PcmClip", conduit_audio::AUDIO_PCM_CLIP_INFO_ID.into())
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
    let authored =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, "endpoint", &profile).unwrap();
    let host = crate::StdHost::new();
    let advertisements = [host.advertisement().clone()];
    let choices =
        conduit_planner::default_expanded_placements(&authored.expanded, &advertisements).unwrap();
    let capacity = crate::installed_std::speech_endpoint_back::CLIP_BYTES as u32;
    let boundaries = BTreeMap::from(
        [
            (PortDirection::Input, "pcm", 669),
            (PortDirection::Output, "clips", capacity),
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
    let plan = conduit_planner::plan_expanded_authoring_with_options(
        &authored,
        &advertisements,
        &choices,
        &["conduit.base/local@1".into()],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: capacity,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundaries,
    )
    .unwrap();
    let [fragment] = plan.fragments.as_slice() else {
        panic!("expected one selected endpoint fragment");
    };
    let lowered = conduit_plan_lowering::lowering::lower_plan_fragment(fragment).unwrap();
    let play =
        conduit_core::bind_active_play(&fragment.plan_id, &fragment.host_id, &fragment.boot_id, 1);
    let mut values = HostedValueStore::new(32, 64, 2048).unwrap();
    let probe = crate::allocation_probe::begin();
    let expected = ordinary_driver_preparation_bytes(fragment).unwrap();
    assert_eq!(probe.finish_bytes(), 0);
    let probe = crate::allocation_probe::begin();
    let _drivers = prepare_operations(fragment, &lowered, &mut values, &play, None, None).unwrap();
    assert_eq!(probe.finish_bytes(), expected);
}

#[test]
fn speech_commit_provider_reservation_matches_prepared_allocations() {
    use conduit_core::kind_id;
    use conduit_tongues::{RECOGNITION_EVENT_VALUE_KIND, SPEAKABLE_TEXT_VALUE_KIND};

    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    conduit_text::install_text_catalogs(&mut startup, &mut profile).unwrap();
    conduit_tongues::install_speech_recognition_catalog(&mut startup, &mut profile).unwrap();
    conduit_tongues::install_speech_commit_catalog(&mut startup, &mut profile).unwrap();
    startup
        .insert_value_kind_alias("RecognitionEvent", kind_id(RECOGNITION_EVENT_VALUE_KIND))
        .unwrap();
    startup
        .insert_value_kind_alias("SpeakableText", kind_id(SPEAKABLE_TEXT_VALUE_KIND))
        .unwrap();
    let source = r#"plot commits (
        >> events: RecognitionEvent...|
        >> text: Text...| <= 1024B
        turns: ChatMessage...| >>
        segments: SpeakableText...| >>
    ) {
        recognize: speech/commit-recognized-turn
        generate: speech/commit-generated-text
        events >> recognize.events
        recognize.message >> turns
        text >> generate.generated
        generate.segments >> segments
    }"#;
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let authored =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, "commits", &profile).unwrap();
    let mut host = crate::StdHost::new();
    host.advertisement.capabilities.extend([
        conduit_std_offers::recognized_turn_commit_offer(),
        conduit_std_offers::generated_speech_commit_offer(),
    ]);
    let plan = host.plan_expanded_local(&authored.expanded).unwrap();
    let [fragment] = plan.fragments.as_slice() else {
        panic!("expected one speech commit fragment");
    };
    let expected = [
        super::super::recognized_turn_commit_back::preparation_bytes(fragment),
        super::super::generated_speech_commit_back::preparation_bytes(fragment),
    ];
    assert!(expected.iter().all(|bytes| *bytes > 0));
    let recognized_probe = crate::allocation_probe::begin();
    let _recognized = super::super::recognized_turn_commit_back::prepare_hosts(fragment);
    assert_eq!(recognized_probe.finish_bytes(), expected[0]);
    let generated_probe = crate::allocation_probe::begin();
    let _generated = super::super::generated_speech_commit_back::prepare_hosts(fragment).unwrap();
    assert_eq!(generated_probe.finish_bytes(), expected[1]);
}
