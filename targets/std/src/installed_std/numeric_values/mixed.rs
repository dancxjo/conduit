//! Real installed owners, same finite Source, separate reference and measured
//! Plays. Only clocks, loss and operator input are supplied by the test.
use super::*;
use crate::{
    kernel_preparation::qualification::{Trace, EXIT_BEFORE, RECORD},
    RegionWorkerError, RunControlRequestId,
};
use conduit_kernel::KernelEventKind as Event;
use conduit_observatory::lane_evidence::{render_lane_evidence, LaneEvidence};
use conduit_plan_lowering::execution_regions::{ExecutionRegionLimits, PreparedExecutionRegions};
use std::time::Instant;

mod physical;

const SPECTRA: &str = include_str!("../../../../../semantics/ai/examples/spectra.conduit");
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Case {
    Clean,
    Short,
    Stop,
    Lost(usize),
}

fn measure(run: &NumericValueRun, traces: &[Trace]) {
    let r = &run.report.retirement;
    let plan = r.plan.as_ref().unwrap();
    let play = r.active_play.as_ref().unwrap();
    let part = &plan.fragments[0];
    let table = PreparedExecutionRegions::prepare(
        plan,
        &part.fragment_id,
        ExecutionRegionLimits {
            maximum_regions: 4,
            maximum_lanes: 4,
            maximum_nodes: 12,
            maximum_cords: 8,
        },
    )
    .unwrap();
    physical::evidence(run, traces, &table);
    let mut samples = vec![];
    for (w, trace) in r.workers.iter().zip(traces) {
        let lane = w.lane;
        let region = &part.execution_regions[lane];
        if matches!(r.workers.len(), 3 | 4) {
            assert!(region
                .admitted_placements
                .iter()
                .all(|id| part.placements.iter().any(
                    |p| &p.placement_id == id && p.is_local_presentation_sink() == (lane == 0)
                )));
        }
        for event in w
            .local_signs
            .iter()
            .filter(|e| e.kind == Event::BackCompleted)
        {
            let id = table
                .lowered()
                .identity
                .placement_for_node(w.original_nodes[usize::from(event.node.0)])
                .unwrap();
            let gear = part
                .placements
                .iter()
                .find(|p| &p.placement_id == id)
                .unwrap();
            if gear.kind_id.as_str() != "numeric/real-dft320" {
                continue;
            }
            let mut steps = trace
                .steps
                .iter()
                .flatten()
                .filter(|s| s.node == event.node);
            let step = steps.next().expect("missing committed transform Step");
            assert!(steps.next().is_none(), "ambiguous transform Step");
            let mut consumed = w
                .local_signs
                .iter()
                .filter(|e| e.node == event.node && e.kind == Event::ValueConsumed);
            assert_eq!(consumed.next().unwrap().sequence, step.consumed);
            assert!(consumed.next().is_none());
            assert!(step.consumed < event.sequence);
            assert!(step.cpus.0 >= 0 && step.cpus.1 >= 0);
            println!(
                "committed={} lane={lane} cpu_endpoints={:?} interval={:?}",
                id.as_str(),
                step.cpus,
                step.time
            );
            samples.push((&region.region_id, step.time));
        }
    }
    let [a, b] = samples[..] else {
        panic!("two committed transforms required")
    };
    assert_eq!(a.0 == b.0, r.workers.len() == 1);
    let pool = &part.execution_regions[0].lane_resource.pool_id;
    let before = r
        .admission_observations
        .iter()
        .find(|o| &o.pool_id == pool)
        .unwrap();
    let held = run.report.held.iter().find(|o| &o.pool_id == pool).unwrap();
    println!(
        "{}",
        render_lane_evidence(
            plan,
            LaneEvidence::Linux {
                play,
                reservation: [before, held],
                samples: [a, b]
            }
        )
        .unwrap()
    );
}

#[test]
fn mixed_installed_retirement() {
    exercise(
        3,
        &[
            NumericValuePolicy::MinimumBacking,
            NumericValuePolicy::BalanceIndependentTransforms,
        ],
    );
}

#[test]
fn physical_lane_equivalence() {
    let available = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut selected = vec![NumericValuePolicy::MinimumBacking];
    for n in [2, 4] {
        if available >= usize::from(n) {
            selected.push(NumericValuePolicy::QualifyReservation(n));
        } else {
            println!("reservation={n} status=unavailable physical_overlap=unavailable");
        }
    }
    exercise(4, &selected);
}

fn exercise(ceiling: u8, policies: &[NumericValuePolicy]) {
    let read = |p| std::fs::read_to_string(p).unwrap().trim().to_string();
    let mut host = InstalledNumericValues::new(
        StdHostConfig {
            host_id: read("/proc/sys/kernel/hostname").into(),
            boot_id: read("/proc/sys/kernel/random/boot_id").into(),
            offer_generation: OfferGeneration(1),
        },
        RegionServiceConfig::new(ceiling),
    )
    .unwrap();
    let mut previous = None;
    let mut reference = None;
    let mut baseline = None;
    let mut next_sign = None;
    let mut play_sequence = 0;
    for case in [
        Case::Clean,
        Case::Short,
        Case::Stop,
        Case::Lost(0),
        Case::Lost(1),
        Case::Clean,
    ] {
        for &policy in policies {
            let stop = RunControl::default();
            let id = RunControlRequestId::new("after-first").unwrap();
            if case == Case::Stop {
                presentation::STOP_AFTER_FIRST.set(Some((stop.clone(), id.clone())));
            }
            let short = case != Case::Clean;
            presentation::SHORT.set(short);
            let loss = if let Case::Lost(n) = case {
                Some(n)
            } else {
                None
            };
            EXIT_BEFORE.set(loss);
            RECORD.with_borrow_mut(|r| *r = Some(Vec::with_capacity(usize::from(ceiling))));
            let now = Instant::now();
            let outcome = host.run(SPECTRA, "spectra", policy, &stop);
            let elapsed = now.elapsed();
            let traces = RECORD.take().unwrap();
            EXIT_BEFORE.set(None);
            presentation::SHORT.set(false);
            let run = match outcome {
                Err(NumericRunError::AfterPresentation(r)) if loss.is_some() => *r,
                other => other.unwrap(),
            };
            let r = &run.report.retirement;
            let plan = r.plan.as_ref().unwrap();
            let part = &plan.fragments[0];
            let play = r.active_play.as_ref().unwrap();
            assert!(verify_plan(plan) && play.has_canonical_id());
            assert_eq!(play.play_sequence, play_sequence);
            play_sequence += 1;
            assert_eq!(part.offer_generation, run.advertisement.offer_generation);
            assert_eq!(
                host.advertisement().offer_generation.0,
                part.offer_generation.0 + 1
            );
            assert_eq!(play.plan_id, plan.plan_id);
            assert_ne!(
                previous.replace(play.active_play_id.clone()),
                Some(play.active_play_id.clone())
            );
            let expected = match policy {
                NumericValuePolicy::MinimumBacking => 1,
                NumericValuePolicy::QualifyReservation(n) => usize::from(n),
                NumericValuePolicy::BalanceIndependentTransforms => {
                    std::thread::available_parallelism().map_or(1, |n| n.get().min(3))
                }
            };
            assert_eq!(r.workers.len(), expected);
            assert_eq!(traces.len(), expected);
            let identity = (
                &plan.source_document_id,
                &plan.checked_plot_id,
                &plan.expanded_plot_id,
            );
            let selected = (identity.0.clone(), identity.1.clone(), identity.2.clone());
            assert_eq!(baseline.get_or_insert(selected.clone()), &selected);
            assert!(r.host_error.is_none());
            let ack = match case {
                Case::Stop => 1,
                Case::Lost(n) => n,
                _ => 2,
            };
            let mut committed = std::collections::BTreeSet::new();
            for (lane, w) in r.workers.iter().enumerate() {
                assert_eq!(w.cancellation, Some(Ok(())));
                assert_eq!(
                    w.failure,
                    (lane == 0 && loss.is_some()).then_some(RegionWorkerError::Stopped)
                );
                assert_eq!(
                    w.local_signs
                        .iter()
                        .filter(|e| e.kind == Event::HostCallCompleted)
                        .count(),
                    if lane == 0 { ack } else { 0 }
                );
                for e in w
                    .local_signs
                    .iter()
                    .filter(|e| e.kind == Event::BackCompleted)
                {
                    assert!(committed.insert(w.original_nodes[usize::from(e.node.0)].0));
                }
            }
            assert_eq!(traces[0].completions, ack);
            assert_eq!(
                traces[0].short_reads,
                if short { traces[0].takes } else { 0 }
            );
            assert!(traces[0].takes >= ack && traces[0].takes <= 2);
            assert_eq!(run.observations.len(), run.sign_identities.len());
            for (sign, obs) in run.sign_identities.iter().zip(&run.observations) {
                assert_eq!(obs.sign_id, sign.sign_id);
                assert_eq!(obs.active_play_id.as_ref(), Some(&play.active_play_id));
                assert_eq!(obs.plan_id.as_ref(), Some(&plan.plan_id));
                assert_eq!(obs.host_id, play.host_id);
                assert_eq!(obs.boot_id, play.boot_id);
                assert_eq!(*next_sign.get_or_insert(sign.sequence), sign.sequence);
                next_sign = Some(sign.sequence + 1);
            }
            println!(
                "retained case={case:?} lanes={expected} play={} signs={}",
                play.active_play_id.as_str(),
                run.sign_identities.len()
            );
            physical::effects(&run, &traces[0]);
            let mut shown = vec![];
            for (i, obs) in run.observations[..ack].iter().enumerate() {
                let ObservationKind::ValuePresented { label, value } = &obs.kind else {
                    panic!("missing Face")
                };
                assert_eq!(label, ["First", "Second"][i]);
                assert_eq!(
                    obs.face_id,
                    Some(
                        bind_face(
                            &play.active_play_id,
                            obs.placement_id.as_ref().unwrap(),
                            i as u64
                        )
                        .face_id
                    )
                );
                shown.push((label.clone(), value.clone()));
            }
            let ObservationKind::PlanTerminal { disposition } =
                &run.observations.last().unwrap().kind
            else {
                panic!("missing terminal")
            };
            match case {
                Case::Stop => {
                    assert_eq!(stop.accepted_stop_request(), Some(id.clone()));
                    assert_eq!(run.report.outcome, RegionRunOutcome::Cancelled(id));
                    assert!(matches!(disposition, TerminalDisposition::Cancelled { .. }));
                }
                Case::Lost(_) => {
                    assert_eq!(
                        run.report.outcome,
                        RegionRunOutcome::WorkerFailure(RegionWorkerError::Stopped)
                    );
                    assert!(matches!(disposition, TerminalDisposition::Failed { .. }));
                }
                _ => {
                    assert_eq!(run.report.outcome, RegionRunOutcome::Drained);
                    assert_eq!(*disposition, TerminalDisposition::Completed);
                    assert_eq!(committed.len(), part.placements.len());
                    assert_eq!(run.results.len(), 2);
                    let mut bins = vec![];
                    for obs in &run.observations[2..4] {
                        let value = InstalledNumericValues::decode_result(plan, obs)
                            .unwrap()
                            .unwrap();
                        let slot = &run.results[obs.placement_id.as_ref().unwrap()];
                        assert_eq!(value.map(f32::to_bits), slot.map(f32::to_bits));
                        bins.push(value.map(f32::to_bits));
                    }
                    let pair = (shown.clone(), bins);
                    assert_eq!(reference.get_or_insert(pair.clone()), &pair);
                    measure(&run, &traces);
                }
            }
            if ack < 2 {
                assert!(run.results.is_empty());
                assert_eq!(run.observations.len(), ack + 1);
                assert_eq!(shown, reference.as_ref().unwrap().0[..ack]);
            } else {
                assert_eq!(run.observations.len(), 5);
            }
            println!("mixed case={case:?} lanes={expected} source={} checked={} expanded={} plan={} play={} host={} boot={} generation={} ack={ack} short={} result={:?} elapsed_ns={} stages={:?} control={} controller={} managed={}",
        identity.0.as_str(),identity.1.as_str(),identity.2.as_str(),plan.plan_id.as_str(),play.active_play_id.as_str(),play.host_id.as_str(),play.boot_id.as_str(),part.offer_generation.0,traces[0].short_reads,run.report.outcome,elapsed.as_nanos(),run.report.timing,run.report.control_bytes,run.report.controller_bytes,r.workers.iter().map(|w|w.memory.unwrap().total_admitted_bytes).sum::<usize>());
        }
    }
}

#[test]
fn unmatched_receiver_keeps_component_cut_and_exact_reservation_requires_capacity() {
    use NumericValuePolicy::*;
    let mut host = InstalledNumericValues::local(RegionServiceConfig::new(2)).unwrap();
    let control = RunControl::default();
    let before = host.advertisement().clone();
    for requested in [0, 3, 4] {
        assert!(
            matches!(host.run(SPECTRA,"spectra",QualifyReservation(requested),&control),
            Err(NumericRunError::Refused(reason)) if reason.contains("reservation unavailable"))
        );
        assert_eq!(host.advertisement(), &before);
    }
    let asymmetric = SPECTRA
        .lines()
        .filter(|line| !line.contains("second-view"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut outputs = None;
    for policy in [MinimumBacking, BalanceIndependentTransforms] {
        let run = host.run(&asymmetric, "spectra", policy, &control).unwrap();
        assert_eq!(run.report.outcome, RegionRunOutcome::Drained);
        assert_eq!(run.observations.len(), 4);
        assert!(
            matches!(&run.observations[0].kind, ObservationKind::ValuePresented{label,..} if label=="First")
        );
        let bins: Vec<_> = run.results.values().map(|b| b.map(f32::to_bits)).collect();
        assert_eq!(bins.len(), 2);
        assert_eq!(outputs.get_or_insert(bins.clone()), &bins);
        let part = &run.report.retirement.plan.as_ref().unwrap().fragments[0];
        if part.execution_regions.len() == 2 {
            let clients = &part.execution_regions[0].admitted_placements;
            assert_eq!(clients.len(), 4);
            let other = &part.execution_regions[1].admitted_placements;
            assert_eq!(other.len(), 3);
            for c in &part.connections {
                if clients.contains(&c.source_placement_id)
                    != clients.contains(&c.sink_placement_id)
                {
                    assert!(part
                        .placements
                        .iter()
                        .any(|p| p.placement_id == c.sink_placement_id
                            && p.is_local_presentation_sink()));
                }
            }
        }
    }
}
