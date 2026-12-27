//! One authored graph, current initialized worker offers and real Std reservations.
//! The operation owners are bounded test Backs. No overlap or speed claim.
use super::*;
use conduit_composite::KernelOperationRegistry;
use conduit_plot::{CheckedPlot, KindSignature, ProfileCatalog, StartupCatalog};
use conduit_std_host::StdHost;

const SOURCE: &str = r#"plot transfers {
    left: test/emit
    right: test/emit-other
    first: test/check
    second: test/check-other
    left.value >> first.value
    right.value >> second.value
}"#;

fn limits() -> CapabilityLimits {
    CapabilityLimits {
        max_active_instances: 2,
        max_queue_items: 2,
        max_queue_bytes: 2,
    }
}

fn checked(effect: bool) -> CheckedPlot {
    from_source(SOURCE, effect)
}

pub(super) fn for_timing(aligned: bool) -> CheckedPlot {
    // The local kernel visits dense nodes in order. Keep the original
    // asymmetric graph and also exercise two sink-first local sequences.
    if aligned {
        from_source(&SOURCE.replace("second", "another"), false)
    } else {
        checked(false)
    }
}

fn from_source(source: &str, effect: bool) -> CheckedPlot {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    for (name, direction) in [
        ("test/emit", PortDirection::Output),
        ("test/emit-other", PortDirection::Output),
        ("test/check-other", PortDirection::Input),
        ("test/check", PortDirection::Input),
    ] {
        startup
            .insert(KindSignature {
                kind: name.into(),
                startup_parameters: vec![],
            })
            .unwrap();
        let port = PortDescriptor {
            port_id: port_id("value"),
            value_kind: kind_id("value/text"),
            direction,
            temporal: PortTemporal::Value,
            abnormal_kind: None,
        };
        let mut laws = conduit_plot::pure_expression_semantic_laws();
        if effect && name == "test/check" {
            for law in &mut laws {
                if let KindSemanticLaw::ExternalEffects(value) = law {
                    *value = ExternalEffectBehavior::Observable;
                }
            }
        }
        profile
            .insert_kind(Kind {
                kind_id: kind_id(name),
                kind_contract_revision: format!("{name}@1").into(),
                inputs: if direction == PortDirection::Input {
                    vec![port.clone()]
                } else {
                    vec![]
                },
                outputs: if direction == PortDirection::Output {
                    vec![port]
                } else {
                    vec![]
                },
                limits: limits(),
                startup_parameters: vec![],
                configuration: vec![],
                shorthand: None,
                semantic_laws: laws,
            })
            .unwrap();
    }
    conduit_plot::parse_with_startup(source, &startup, &profile).unwrap()
}

pub(super) fn initialized(
    plot: &CheckedPlot,
    counts: &Arc<fixture::Counts>,
) -> (StdHost, KernelOperationRegistry) {
    let mut registry = KernelOperationRegistry::new();
    let mut capabilities = Vec::new();
    for gear in &plot.gears {
        let name = gear.kind_id.as_str();
        registry
            .install(fixture::Factory {
                byte: if name.ends_with("-other") { 43 } else { 42 },
                implementation: name.into(),
                counts: counts.clone(),
            })
            .unwrap();
        capabilities.push(capability_offer_from_parts!{
            semantic_contract: gear.semantic_contract.clone(), startup_parameters: gear.startup_parameters.clone(), shorthand: gear.shorthand.clone(),
            capability_id: name.into(), kind_id: gear.kind_id.clone(), kind_contract_revision: gear.kind_contract_revision.clone(),
            implementation: ImplementationOffer{execution_profile_id:"test/worker".into(),implementation_id:name.into(),artifact_id:name.into()},
            inputs: gear.inputs.clone(), outputs: gear.outputs.clone(), host_calls: vec![], resource_requirements: vec![], authority_requirements: vec![], limits: limits(),
        });
    }
    let (host_id, boot_id) = if counts.timing.is_some() {
        let read = |path| std::fs::read_to_string(path).unwrap().trim().to_owned();
        (
            read("/proc/sys/kernel/hostname"),
            read("/proc/sys/kernel/random/boot_id"),
        )
    } else {
        ("test/linux".to_owned(), "test/boot".to_owned())
    };
    let host = StdHost::from_advertisement(HostAdvertisement {
        declared_name: None,
        protocol_version: PROTOCOL_VERSION,
        host_id: host_id.into(),
        boot_id: boot_id.into(),
        offer_generation: OfferGeneration(1),
        profile: "test/checked-regions".into(),
        bases: vec![],
        resources: vec![],
        capabilities,
        planner_capabilities: vec![],
    })
    .unwrap();
    (host, registry)
}

#[test]
fn checked_transfers_reserve_and_retire_one_two_four_linux_workers() {
    let plot = checked(false);
    let counts = Arc::new(fixture::Counts::default());
    let (mut host, registry) = initialized(&plot, &counts);
    for lanes in [1u8, 2, 4] {
        let config = RegionServiceConfig::new(lanes);
        let mut service = InitializedRegionService::initialize(&mut host, config).unwrap();
        let draft = draft(&plot, &service);
        let f = &draft.fragments[0];
        let sources = f
            .connections
            .iter()
            .map(|c| c.source_placement_id.clone())
            .collect::<Vec<_>>();
        let sinks = f
            .connections
            .iter()
            .map(|c| c.sink_placement_id.clone())
            .collect::<Vec<_>>();
        assert_eq!(sources.len(), 2);
        let groups = match lanes {
            1 => vec![sources.into_iter().chain(sinks).collect()],
            2 => vec![sinks, sources],
            _ => sinks
                .into_iter()
                .chain(sources)
                .map(|id| vec![id])
                .collect(),
        };
        assert!(service
            .select_plan_regions(draft.clone(), groups.clone(), u32::MAX)
            .is_err());
        if lanes < 4 {
            assert!(service
                .select_plan_regions(draft.clone(), fixture::groups(&draft), 4096)
                .is_err());
        }
        if lanes > 1 {
            let mut reversed = groups.clone();
            reversed.reverse();
            assert!(service
                .select_plan_regions(draft.clone(), reversed, 4096)
                .unwrap_err()
                .contains("UnsupportedPlan"));
        }
        assert!(service.active_play().is_none());
        assert_eq!(service.prepared_region_count(), 0);
        let plan = service
            .select_plan_regions(draft.clone(), groups, 4096)
            .unwrap();
        assert!(verify_plan(&plan));
        assert_eq!(plan.source_document_id, plot.source_document_id);
        assert_eq!(plan.checked_plot_id, plot.checked_plot_id);
        assert_eq!(plan.expanded_plot_id, plot.expanded_plot_id);
        assert_eq!(plan.fragments[0].connections, f.connections);
        assert_ne!(plan.plan_id, draft.plan_id);
        let before = counts.consumed.load(Ordering::SeqCst);
        let dropped = counts.dropped.load(Ordering::SeqCst);
        service.prepare(plan.clone(), &registry).unwrap();
        assert_eq!(
            service.prepared_transfer_bytes(),
            Some(if lanes == 1 { 0 } else { 2 })
        );
        assert_eq!(service.prepared_region_count(), usize::from(lanes));
        let held = service.current_resource_observations().unwrap();
        assert_eq!(held.len(), 2);
        assert!(held.iter().all(|o| o.unreserved_units == 0));
        assert_eq!(
            service.admission_observations()[0].unreserved_units,
            u32::from(lanes)
        );
        assert_eq!(
            service.admission_observations()[1].unreserved_units,
            u32::from(lanes) * config.worker_memory_bytes
        );
        assert_eq!(counts.consumed.load(Ordering::SeqCst), before);
        let mut execution = service.into_execution().unwrap();
        let play = execution.active_play().clone();
        for _ in 0..3 {
            advance(&mut execution);
            if counts.consumed.load(Ordering::SeqCst) == before + 2 {
                break;
            }
        }
        assert_eq!(counts.consumed.load(Ordering::SeqCst), before + 2);
        let receipt = execution.shutdown();
        retired(&receipt, &plan, &play);
        assert_eq!(receipt.workers.len(), usize::from(lanes));
        for worker in &receipt.workers {
            let memory = worker.memory.as_ref().unwrap();
            assert_eq!(memory.scratch_bytes, 4096);
            assert_eq!(memory.stack_reservation_bytes, config.stack_bytes as usize);
            assert_eq!(
                memory.total_admitted_bytes,
                memory.kernel_backing_bytes
                    + memory.identity_backing_bytes
                    + memory.scratch_bytes
                    + memory.stack_reservation_bytes
            );
            assert!(memory.total_admitted_bytes <= config.worker_memory_bytes as usize);
        }
        assert_eq!(counts.dropped.load(Ordering::SeqCst), dropped + 4);
        println!(
            "lanes={lanes} source={} plan={} play={}",
            plan.source_document_id.as_str(),
            plan.plan_id.as_str(),
            play.active_play_id.as_str()
        );
    }
}

pub(super) fn draft(plot: &CheckedPlot, service: &InitializedRegionService<'_>) -> Plan {
    let hosts = std::slice::from_ref(service.advertisement().unwrap());
    let placements = conduit_planner::default_placements(plot, hosts).unwrap();
    conduit_planner::plan_with_connection_limits(
        plot,
        hosts,
        &placements,
        &["conduit.base/local@1".into()],
        1,
        2,
    )
    .unwrap()
}

#[test]
fn effect_or_short_mailbox_refuses_before_play_and_keeps_quota() {
    for effect in [false, true] {
        let plot = checked(effect);
        let counts = Arc::new(fixture::Counts::default());
        let (mut host, registry) = initialized(&plot, &counts);
        let mut config = RegionServiceConfig::new(4);
        if !effect {
            config.transfer_bytes = 1;
        }
        let mut service = InitializedRegionService::initialize(&mut host, config).unwrap();
        let before = service.current_resource_observations().unwrap();
        let plan = draft(&plot, &service);
        let groups = plan.fragments[0]
            .startup_order
            .iter()
            .map(|id| vec![id.clone()])
            .collect();
        let derived = service
            .prepare_pure_regions(plan.clone(), 4096, &registry)
            .unwrap_err();
        assert!(
            derived.contains(if effect {
                "MovementIneligible"
            } else {
                "mailbox profile"
            }),
            "{derived}"
        );
        assert!(service.prepared_plan().is_none());
        let selected = service.select_plan_regions(plan, groups, 4096);
        if effect {
            assert!(selected.unwrap_err().contains("MovementIneligible"));
        } else {
            let err = service.prepare(selected.unwrap(), &registry).unwrap_err();
            assert!(err.contains("mailbox profile"), "{err}");
        }
        assert_eq!(service.prepared_region_count(), 0);
        assert!(service.active_play().is_none());
        assert!(service.start().is_err());
        let after = service.current_resource_observations().unwrap();
        assert_eq!(before.len(), 2);
        assert_eq!(after.len(), 2);
        for (a, b) in before.iter().zip(after) {
            assert_eq!(a.pool_id, b.pool_id);
            assert_eq!(a.unreserved_units, b.unreserved_units);
        }
        assert_eq!(counts.consumed.load(Ordering::SeqCst), 0);
        assert_eq!(counts.dropped.load(Ordering::SeqCst), 0);
        assert_eq!(service.prepared_transfer_bytes(), None);
        let receipt = service.shutdown();
        assert!(receipt.host_error.is_none());
        assert!(receipt.workers.iter().all(|worker| worker.memory.is_none()));
    }
}

#[test]
fn same_profile_reinitialization_rejects_old_generation_before_back_construction() {
    let plot = checked(false);
    let counts = Arc::new(fixture::Counts::default());
    let (mut host, registry) = initialized(&plot, &counts);
    let config = RegionServiceConfig::new(1);
    let select = |service: &InitializedRegionService<'_>| {
        let plan = draft(&plot, service);
        let group = plan.fragments[0].startup_order.clone();
        service
            .select_plan_regions(plan, vec![group], 4096)
            .unwrap()
    };
    let original = InitializedRegionService::initialize(&mut host, config).unwrap();
    let stale_draft = draft(&plot, &original);
    let stale = select(&original);
    assert!(original.shutdown().host_error.is_none());
    let mut service = InitializedRegionService::initialize(&mut host, config).unwrap();
    let current = select(&service);
    assert_ne!(
        stale.fragments[0].offer_generation,
        current.fragments[0].offer_generation
    );
    assert!(service
        .prepare_pure_regions(stale_draft, 4096, &registry)
        .unwrap_err()
        .contains("stale"));
    let err = service.prepare(stale, &registry).unwrap_err();
    assert!(err.contains("current host boot and offer"), "{err}");
    assert_eq!(counts.dropped.load(Ordering::SeqCst), 0);
    assert_eq!(service.prepared_transfer_bytes(), None);
    assert!(service.start().is_err());
    service.prepare(current, &registry).unwrap();
    assert_eq!(service.prepared_transfer_bytes(), Some(0));
    let receipt = service.shutdown();
    assert!(receipt.host_error.is_none());
    assert_eq!(counts.dropped.load(Ordering::SeqCst), 4);
    assert_eq!(counts.consumed.load(Ordering::SeqCst), 0);
}
