//! The Host owns planning, dispatch, bounded stop and retirement. No manual
//! worker command or test-side scheduling loop occurs on this path.
use super::*;
use conduit_std_host::{RegionRunBudget, RegionRunOutcome, RunControl, RunControlRequestId};
fn budget(lanes: u8) -> RegionRunBudget {
    RegionRunBudget {
        service: RegionServiceConfig::new(lanes),
        scratch_bytes_per_lane: 4096,
        cord_bytes: 16384,
        maximum_rounds: 64,
    }
}
fn install(
    mut registry: KernelOperationRegistry,
    plan: &Plan,
) -> Result<KernelOperationRegistry, String> {
    for owner in FixedNumericOperationFactory::for_plan(plan, &Default::default())? {
        registry.install(owner)?;
    }
    Ok(registry)
}
#[test]
fn installed_checked_value_lifecycle_matches_reference() {
    let reference = run(1, Trial::Reference).unwrap();
    let cold = wall();
    let (mut host, plot, _) = spectral_setup(&Default::default());
    println!("installed source_and_host_ns={}", wall() - cold);
    let mut plays = std::collections::BTreeSet::new();
    for pass in 0..6 {
        let measured = pass >= 3;
        let mut order = [1, 2, 4];
        order.rotate_left(pass % 3);
        for lanes in order {
            let begin = wall();
            let seen: [Observed<322>; 2] = Default::default();
            let mut registry = endpoints(&impulses(), &seen);
            let mut probes: BTreeMap<PlacementId, Probe> = Default::default();
            let control = RunControl::default();
            let start = wall();
            let cpu_start = cpu();
            let report = host
                .run_checked_value_regions(&plot, budget(lanes), &control, |plan| {
                    if !measured {
                        return install(registry, plan);
                    }
                    for p in &plan.fragments[0].placements {
                        if p.kind_id.as_str() == "numeric/real-dft320" {
                            probes.insert(p.placement_id.clone(), Default::default());
                        }
                    }
                    let mut owners =
                        FixedNumericOperationFactory::for_plan(plan, &Default::default())?;
                    assert_eq!(owners.len(), 1);
                    registry.install(Instrumented {
                        owner: owners.pop().unwrap(),
                        probes: probes.clone(),
                    })?;
                    Ok(registry)
                })
                .unwrap();
            let controller_cpu = cpu() - cpu_start;
            let end = wall();
            assert_eq!(report.outcome, RegionRunOutcome::Drained);
            let receipt = &report.retirement;
            let plan = receipt.plan.as_ref().unwrap();
            let play = receipt.active_play.as_ref().unwrap();
            assert!(verify_plan(plan) && play.has_canonical_id());
            assert_eq!(play.plan_id, plan.plan_id);
            assert_eq!(play.play_sequence, plays.len() as u64);
            assert!(plays.insert(play.active_play_id.clone()));
            if measured {
                let (a, b, overlap) = committed_overlap(receipt, &report.held, &probes);
                println!(
                    "installed_work pass={pass} lanes={lanes} dft_cpu_ns={} overlap_ns={overlap}",
                    a.cpu_ns + b.cpu_ns
                );
            }
            assert_eq!(play.host_id, host.advertisement().host_id);
            assert_eq!(play.boot_id, host.advertisement().boot_id);
            retired(receipt, plan, play);
            let fragment = &plan.fragments[0];
            assert_eq!(fragment.execution_regions.len(), lanes as usize);
            let lane = |id| {
                fragment
                    .execution_regions
                    .iter()
                    .position(|r| r.admitted_placements.contains(id))
                    .unwrap()
            };
            let cuts = fragment
                .connections
                .iter()
                .filter(|c| lane(&c.source_placement_id) != lane(&c.sink_placement_id))
                .count();
            if lanes == 4 {
                assert!(cuts > 0);
            }
            check_delivery(receipt, cuts);
            let result = ResultFrame {
                source: plan.source_document_id.clone(),
                checked: plan.checked_plot_id.clone(),
                expanded: plan.expanded_plot_id.clone(),
                bits: seen.map(|s| s.get().unwrap().map(f32::to_bits)),
            };
            assert_eq!(reference, result);
            let managed: usize = receipt
                .workers
                .iter()
                .map(|w| w.memory.unwrap().total_admitted_bytes)
                .sum();
            println!("installed pass={pass} lanes={lanes} endpoint_ns={} lifecycle_ns={} checked_to_retired_ns={} controller_cpu_ns={controller_cpu} drive_ns={} managed={managed} control={} controller={} cuts={cuts} stages={:?} source={} plan={} play={}",start-begin,end-start,end-begin,report.timing.drive.as_nanos(),report.control_bytes,report.controller_bytes,report.timing,plan.source_document_id.as_str(),play.plan_id.as_str(),play.active_play_id.as_str());
        }
    }
}
#[test]
fn installed_preflight_stop_and_exhaustion_never_replay() {
    for stop in [true, false] {
        let seen: [Observed<322>; 2] = Default::default();
        let (mut host, plot, registry) = spectral_setup(&seen);
        let mut short = budget(2);
        short.scratch_bytes_per_lane =
            short.service.worker_memory_bytes - short.service.stack_bytes + 1;
        let err = host
            .run_checked_value_regions(&plot, short, &RunControl::default(), |_| {
                panic!("owner reached")
            })
            .err()
            .unwrap();
        assert!(err.contains("storage profile"), "{err}");
        let mut one = budget(2);
        one.maximum_rounds = 1;
        let control = RunControl::default();
        let id = RunControlRequestId::new("stop").unwrap();
        if stop {
            control.request_stop(id.clone()).unwrap();
        }
        let report = host
            .run_checked_value_regions(&plot, one, &control, |plan| install(registry, plan))
            .unwrap();
        assert_eq!(
            report.outcome,
            if stop {
                RegionRunOutcome::Cancelled(id)
            } else {
                RegionRunOutcome::RoundLimit
            }
        );
        assert_eq!(report.rounds, u32::from(!stop));
        assert!(seen.iter().all(|s| s.get().is_none()));
        let receipt = &report.retirement;
        let play = receipt.active_play.as_ref().unwrap();
        assert_eq!(play.play_sequence, 0);
        retired(receipt, receipt.plan.as_ref().unwrap(), play);
        if stop {
            assert!(receipt.workers.iter().all(|w| w
                .local_signs
                .iter()
                .all(|s| s.kind != conduit_kernel::KernelEventKind::BackCompleted)));
            assert!(host
                .run_checked_value_regions(&plot, one, &control, |_| panic!("replayed"))
                .is_err());
        }
    }
}

// Adversarial controlled output: the first sink loses its worker during the
// commit callback. This is a failure after computation, not a retryable input.
#[test]
fn installed_late_worker_loss_retires_without_reissuing_a_committed_step() {
    use conduit_std_host::RegionWorkerError;
    let seen: [Observed<322>; 2] = Default::default();
    let (mut host, plot, registry) = spectral_setup(&seen);
    let mut short = budget(4);
    short.service.transfer_bytes = 1;
    let refused = host
        .run_checked_value_regions(&plot, short, &RunControl::default(), |plan| {
            install(registry, plan)
        })
        .err()
        .unwrap();
    assert!(refused.contains("mailbox profile"), "{refused}");
    assert!(seen.iter().all(|slot| slot.get().is_none()));
    // Force the sink's once-only publication check to fail.
    seen[0].set([7.; 322]).unwrap();
    let failed = host
        .run_checked_value_regions(&plot, budget(2), &RunControl::default(), |plan| {
            install(endpoints(&impulses(), &seen), plan)
        })
        .unwrap();
    assert!(
        matches!(
            failed.outcome,
            RegionRunOutcome::WorkerFailure(
                RegionWorkerError::Poisoned | RegionWorkerError::Panicked
            )
        ),
        "{:?}",
        failed.outcome
    );
    let retired_a = failed.retirement;
    let a = retired_a.active_play.as_ref().unwrap();
    assert_eq!(a.play_sequence, 0);
    assert!(retired_a.host_error.is_none());
    assert_eq!(
        retired_a
            .workers
            .iter()
            .filter(|w| w.failure == Some(RegionWorkerError::Panicked))
            .count(),
        1
    );
    for worker in &retired_a.workers {
        assert_eq!(worker.cancellation, Some(Ok(())));
        let mut completed = std::collections::BTreeSet::new();
        for sign in &worker.local_signs {
            if sign.kind == conduit_kernel::KernelEventKind::BackCompleted {
                assert!(completed.insert(sign.node.0));
            }
        }
    }
    let old = seen[1].get().copied();
    let fresh: [Observed<322>; 2] = Default::default();
    let next = host
        .run_checked_value_regions(&plot, budget(2), &RunControl::default(), |plan| {
            install(endpoints(&impulses(), &fresh), plan)
        })
        .unwrap();
    assert_eq!(next.outcome, RegionRunOutcome::Drained);
    let b = next.retirement.active_play.as_ref().unwrap();
    assert_eq!(b.play_sequence, 1);
    assert_ne!(a.active_play_id, b.active_play_id);
    assert_ne!(a.plan_id, b.plan_id);
    check_delivery(&next.retirement, 0);
    assert!(fresh.iter().all(|slot| slot.get().is_some()));
    assert_eq!(seen[0].get(), Some(&[7.; 322]));
    assert_eq!(seen[1].get().copied(), old);
}
