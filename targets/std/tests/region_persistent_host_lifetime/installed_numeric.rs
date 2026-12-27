//! Only regular Source and a Host profile enter execution. No test Back.
use super::*;
use conduit_std_host::{
    InstalledNumericValues, NumericValuePolicy::*, RegionRunOutcome, RunControl,
    RunControlRequestId, StdHostConfig,
};
fn host(capacity: RegionServiceConfig) -> InstalledNumericValues {
    let read = |file| std::fs::read_to_string(file).unwrap().trim().to_string();
    InstalledNumericValues::new(
        StdHostConfig {
            host_id: read("/proc/sys/kernel/hostname").into(),
            boot_id: read("/proc/sys/kernel/random/boot_id").into(),
            offer_generation: OfferGeneration(1),
        },
        capacity,
    )
    .unwrap()
}

fn source(width: usize) -> String {
    let mut source = String::from("plot spectra {\n");
    for (name, index, amplitude) in [("first", 0, "1.0"), ("second", 160, "0.5")] {
        let input = (0..width)
            .map(|i| if i == index { amplitude } else { "0.0" })
            .collect::<Vec<_>>()
            .join(", ");
        source.push_str(&format!(" {name}-frame: structured-info/literal(value = [{input}])\n {name}-dft: numeric/real-dft320\n {name}: structured-info/result\n {name}-frame.value >> {name}-dft.value\n {name}-dft.result >> {name}.value\n"));
    }
    source.push_str("}\n");
    source
}
#[test]
fn installed_numeric_values() {
    let source = source(320);
    let init = Instant::now();
    let mut host = host(RegionServiceConfig::new(2));
    println!("numeric_init_ns={}", init.elapsed().as_nanos());
    let mut reference = None;
    for i in 0..6 {
        let policy = if i % 2 == 0 {
            MinimumBacking
        } else {
            BalanceIndependentTransforms
        };
        let start = Instant::now();
        let run = host
            .run(&source, "spectra", policy, &RunControl::default())
            .unwrap();
        let elapsed = start.elapsed();
        let report = run.report;
        assert_eq!(report.outcome, RegionRunOutcome::Drained);
        let receipt = &report.retirement;
        let plan = receipt.plan.as_ref().unwrap();
        let play = receipt.active_play.as_ref().unwrap();
        assert!(verify_plan(plan) && play.has_canonical_id());
        assert_eq!(play.play_sequence, i);
        assert_eq!(play.plan_id, plan.plan_id);
        retired(receipt, plan, play);
        let expected = if policy == MinimumBacking
            || !std::thread::available_parallelism().is_ok_and(|n| n.get() >= 2)
        {
            1
        } else {
            2
        };
        assert_eq!(receipt.workers.len(), expected);
        assert_eq!(run.results.len(), 2);
        let mut bits = std::collections::BTreeMap::new();
        for gear in &plan.fragments[0].placements {
            if gear.kind_id.as_str() != "structured-info/result" {
                continue;
            }
            let spectrum = &run.results[&gear.placement_id];
            let name = gear.gear_id.as_str();
            for k in 0..161 {
                let expected = match name {
                    "spectra/first" => 1.0,
                    "spectra/second" if k % 2 == 0 => 0.5,
                    "spectra/second" => -0.5,
                    _ => panic!("unexpected sink {name}"),
                };
                assert!((spectrum[k * 2] - expected).abs() < 1e-6);
                assert!(spectrum[k * 2 + 1].abs() < 1e-6);
            }
            bits.insert(gear.gear_id.clone(), spectrum.map(f32::to_bits));
        }
        assert_eq!(bits.len(), 2);
        let identity = (
            plan.source_document_id.clone(),
            plan.checked_plot_id.clone(),
            plan.expanded_plot_id.clone(),
            bits,
        );
        assert_eq!(&identity, reference.get_or_insert(identity.clone()));
        let memory: usize = receipt
            .workers
            .iter()
            .map(|w| w.memory.unwrap().total_admitted_bytes)
            .sum();
        println!("owned lanes={expected} run_ns={} drive_ns={} managed={memory} control={} controller={} stages={:?} source={} plan={} play={}",elapsed.as_nanos(),report.timing.drive.as_nanos(),report.control_bytes,report.controller_bytes,report.timing,plan.source_document_id.as_str(),play.plan_id.as_str(),play.active_play_id.as_str());
    }
}

#[test]
fn installed_numeric_refusal_and_stop() {
    let mut owner = host(RegionServiceConfig::new(1));
    let valid = source(320);
    for bad in [
        source(319),
        valid.replace("structured-info/result", "face/structured-info"),
        valid.replace("numeric/real-dft320", "numeric/flow-real-dft320"),
    ] {
        assert!(owner
            .run(
                &bad,
                "spectra",
                BalanceIndependentTransforms,
                &RunControl::default()
            )
            .is_err());
    }
    let control = RunControl::default();
    let request = RunControlRequestId::new("halt").unwrap();
    control.request_stop(request.clone()).unwrap();
    let stopped = owner
        .run(&valid, "spectra", BalanceIndependentTransforms, &control)
        .unwrap();
    assert_eq!(stopped.report.outcome, RegionRunOutcome::Cancelled(request));
    assert!(stopped.results.is_empty());
    assert_eq!(
        stopped.report.retirement.active_play.unwrap().play_sequence,
        0
    );
    let fresh = owner
        .run(
            &valid,
            "spectra",
            BalanceIndependentTransforms,
            &RunControl::default(),
        )
        .unwrap();
    assert_eq!(fresh.report.retirement.workers.len(), 1);
    assert_eq!(fresh.results.len(), 2);
    let mut tiny = RegionServiceConfig::new(2);
    tiny.worker_memory_bytes = tiny.stack_bytes;
    assert!(host(tiny)
        .run(
            &valid,
            "spectra",
            BalanceIndependentTransforms,
            &RunControl::default()
        )
        .is_err());
}

#[test]
fn installed_numeric_presentation() {
    use conduit_core::{bind_face, ObservationKind, TerminalDisposition};
    use conduit_kernel::KernelEventKind;
    let source = include_str!("../../../../semantics/ai/examples/spectra.conduit");
    let mut owner = host(RegionServiceConfig::new(2));
    let mut isolated = host(RegionServiceConfig::new(3));
    let mut reference = None;
    for pass in 0..9 {
        let policy = if pass % 3 == 0 {
            MinimumBacking
        } else {
            BalanceIndependentTransforms
        };
        let started = Instant::now();
        let (selected, ceiling) = match pass % 3 {
            0 => (&mut owner, 1),
            1 => (&mut owner, 2),
            _ => (&mut isolated, 3),
        };
        let run = selected
            .run(source, "spectra", policy, &RunControl::default())
            .unwrap();
        let elapsed = started.elapsed();
        let report = &run.report;
        let retired = &report.retirement;
        let plan = retired.plan.as_ref().unwrap();
        let play = retired.active_play.as_ref().unwrap();
        let lanes = retired.workers.len();
        assert_eq!(
            lanes,
            std::thread::available_parallelism().map_or(1, |n| n.get().min(ceiling))
        );
        if lanes == 3 {
            let fragment = &plan.fragments[0];
            let clients = &fragment.execution_regions[0].admitted_placements;
            assert_eq!(clients.len(), 2);
            assert!(fragment
                .placements
                .iter()
                .all(|p| clients.contains(&p.placement_id) == p.is_local_presentation_sink()));
        }
        assert_eq!(report.outcome, RegionRunOutcome::Drained);
        assert_eq!(run.observations.len(), 5);
        assert_eq!(run.results.len(), 2);
        let part = &plan.fragments[0];
        let mut visible = vec![];
        for (seq, sign) in run.observations[..2].iter().enumerate() {
            let ObservationKind::ValuePresented { label, value } = &sign.kind else {
                panic!("missing Face")
            };
            let id = sign.placement_id.as_ref().unwrap();
            assert!(part.execution_regions[0].admitted_placements.contains(id));
            assert_eq!(
                sign.face_id.as_ref().unwrap(),
                &bind_face(&play.active_play_id, id, seq as u64).face_id
            );
            let cord = part
                .connections
                .iter()
                .find(|c| &c.sink_placement_id == id)
                .unwrap();
            assert_eq!(sign.connection_id.as_ref().unwrap(), &cord.connection_id);
            let other = run.observations[2..4]
                .iter()
                .find(|s| {
                    part.connections.iter().any(|c| {
                        Some(&c.connection_id) == s.connection_id.as_ref()
                            && c.source_placement_id == cord.source_placement_id
                    })
                })
                .unwrap();
            assert!(matches!(&other.kind,ObservationKind::ValueAccepted{value:v} if v==value));
            visible.push((label.clone(), value.clone()));
        }
        for (lane, w) in retired.workers.iter().enumerate() {
            for kind in [
                KernelEventKind::HostCallRequested,
                KernelEventKind::HostCallCompleted,
            ] {
                assert_eq!(
                    w.local_signs.iter().filter(|s| s.kind == kind).count(),
                    if lane == 0 { 2 } else { 0 }
                );
            }
        }
        assert!(matches!(
            run.observations[4].kind,
            ObservationKind::PlanTerminal {
                disposition: TerminalDisposition::Completed
            }
        ));
        let semantic = (
            plan.source_document_id.clone(),
            plan.checked_plot_id.clone(),
            plan.expanded_plot_id.clone(),
            visible,
        );
        assert_eq!(&semantic, reference.get_or_insert(semantic.clone()));
        println!("present source={} pass={pass} lanes={lanes} elapsed_ns={} drive_ns={} plan={} play={} backing={} stages={:?}",plan.source_document_id.as_str(),elapsed.as_nanos(),report.timing.drive.as_nanos(),plan.plan_id.as_str(),play.active_play_id.as_str(),report.control_bytes,report.timing);
    }
    // Overflow on the other branch while the first is ready. A fresh
    // operation must see exactly its own results after failure retirement.
    let overflow = source.replacen("0.5, 0.0", "2.0e38, 2.0e38", 1);
    assert_ne!(overflow, source);
    for policy in [MinimumBacking, BalanceIndependentTransforms] {
        let err = owner
            .run(&overflow, "spectra", policy, &RunControl::default())
            .err()
            .unwrap();
        assert!(
            err.to_string()
                .contains("numeric Play did not retire cleanly"),
            "{err}"
        );
        if let conduit_std_host::NumericRunError::AfterPresentation(partial) = err {
            assert!(partial.results.is_empty());
            let [first, terminal] = partial.observations.as_slice() else {
                panic!("wrong failure prefix")
            };
            assert!(
                matches!(&first.kind,ObservationKind::ValuePresented{label,..} if label=="First")
            );
            assert!(matches!(
                terminal.kind,
                ObservationKind::PlanTerminal {
                    disposition: TerminalDisposition::Failed { .. }
                }
            ));
            assert_eq!(first.active_play_id, terminal.active_play_id);
            println!(
                "overflow after acknowledged First on {} lanes",
                partial.report.retirement.workers.len()
            );
        }
        let fresh = owner
            .run(source, "spectra", policy, &RunControl::default())
            .unwrap();
        assert_eq!(fresh.observations.len(), 5);
        for (s, (label0, value0)) in fresh
            .observations
            .iter()
            .zip(&reference.as_ref().unwrap().3)
        {
            assert!(
                matches!(&s.kind,ObservationKind::ValuePresented {label,value} if label==label0 && value==value0)
            );
        }
    }
    let stop = RunControl::default();
    stop.request_stop(RunControlRequestId::new("before-presentation").unwrap())
        .unwrap();
    let cancelled = owner
        .run(source, "spectra", BalanceIndependentTransforms, &stop)
        .unwrap();
    assert_eq!(cancelled.observations.len(), 1);
    assert!(matches!(
        cancelled.observations[0].kind,
        ObservationKind::PlanTerminal {
            disposition: TerminalDisposition::Cancelled { .. }
        }
    ));
    let mut small = RegionServiceConfig::new(2);
    small.transfer_bytes = 16383;
    let err = host(small)
        .run(
            source,
            "spectra",
            BalanceIndependentTransforms,
            &RunControl::default(),
        )
        .err()
        .unwrap();
    assert!(err.to_string().contains("mailbox"), "{err}");
}
