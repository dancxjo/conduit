//! Separate hosted lifecycle conformance. Never a registered release result.
//! Compare issuer response and total serial work with the same submitted load.
use super::*;
use std::io::BufRead;

// Even at four queued peers per arm the finite 1,041-entry ledger covers
// calibration, the entire paired horizon and a fresh independent recovery Play.
const COUNT: u16 = 96;
const PEERS: usize = 4;

fn ticks(start: &MonotonicInstant, end: &MonotonicInstant) -> u64 {
    assert_eq!(start.clock(), end.clock());
    end.ticks().checked_sub(start.ticks()).unwrap()
}

// Both arms own four other generic requests when loaded. A local foreground
// submission is independent of that queue and runs first. All four still drain
// before the next trial. This is issuer ordering, not parallel execution.
fn trial(
    host: &mut StdHost,
    e: &Evaluation<'_>,
    log: &mut Log,
    label: &str,
    local: bool,
    loaded: bool,
    same_order: bool,
) -> Result<(Sample, u64), Error> {
    let old = e.costs.previous();
    let count = if loaded { PEERS } else { 0 };
    let mut peers = Vec::with_capacity(count);
    let start = now(e.clock)?;
    let priority = local && !same_order;
    if !priority {
        for _ in 0..count {
            peers.push(submit(host, old, e.inputs, e.clock, None)?);
        }
    }
    let measured = submit(
        host,
        if local { e.costs.candidate() } else { old },
        e.inputs,
        e.clock,
        Some(start.clone()),
    )?;
    if priority {
        for _ in 0..count {
            peers.push(submit(host, old, e.inputs, e.clock, None)?);
        }
    }
    let end = now(e.clock)?;
    record(log, label, priority, &measured, &peers)?;
    trial_span(log, label, &start, &end)?;
    Ok((measured, ticks(&start, &end)))
}

fn trial_span(
    log: &mut Log,
    label: &str,
    start: &MonotonicInstant,
    end: &MonotonicInstant,
) -> Result<(), Error> {
    log.row(&json!({"case":"trial","label":label,"start":start,"end":end}))?;
    eprintln!("trial={label} bounds={}..{}", start.ticks(), end.ticks());
    Ok(())
}

fn record(
    log: &mut Log,
    label: &str,
    local: bool,
    sample: &Sample,
    peers: &[Sample],
) -> Result<(), Error> {
    if local {
        log.execution(label, sample)?;
    }
    for (i, peer) in peers.iter().enumerate() {
        log.execution(&format!("{label}/peer/{i}"), peer)?;
    }
    if !local {
        log.execution(label, sample)?;
    }
    Ok(())
}

fn calibration(host: &mut StdHost, e: &Evaluation<'_>, log: &mut Log) -> Result<Pairs, Error> {
    let mut samples = Pairs {
        old: Vec::with_capacity(3),
        new: Vec::with_capacity(3),
        epochs: Vec::with_capacity(3),
    };
    for i in 0..3 {
        for local in [i == 1, i != 1] {
            let (sample, _) = trial(
                host,
                e,
                log,
                &format!("load/{i}/{local}"),
                local,
                true,
                false,
            )?;
            if local {
                samples.new.push(sample);
            } else {
                samples.old.push(sample);
            }
        }
        samples.epochs.push(now(e.clock)?);
    }
    Ok(samples)
}

#[derive(Default)]
struct Decisions {
    retained: ReluctantReplanGate,
    oracle: ReluctantReplanGate,
}

impl Decisions {
    fn rebuild(
        &mut self,
        facts: &ReplacementCostFacts<'_>,
        policy: ReluctantReplanPolicy,
        observations: &[ReplanCostObservation<'_>],
        current: &CostEvaluationContext<'_>,
    ) -> Result<(Box<ReluctantReplanDecision>, u64), Error> {
        let mut meter = work();
        let (old, new) = facts.gears();
        let fresh = ReplacementCostFacts::admit(
            facts.previous(),
            old,
            facts.candidate(),
            new,
            facts.components().map(Some),
            facts.residences(),
            std::slice::from_ref(current),
            &mut meter,
        )
        .map_err(fail)?;
        let rebuilt = self
            .oracle
            .evaluate(policy, &fresh, observations, current, &mut meter)
            .map_err(fail)?;
        Ok((Box::new(rebuilt), meter.spent()))
    }
    fn decide(
        &mut self,
        host: &mut StdHost,
        samples: &Pairs,
        request: StdReluctantReplanRequest<'_>,
        log: &mut Log,
        label: &str,
    ) -> Result<Option<Sample>, Error> {
        let facts = request.costs;
        let StdReluctantReplanRequest {
            policy,
            observations,
            context,
            ..
        } = request;
        // The epoch is the pair collection time. Do not extend the measured
        // inputs' lifetime by assigning them that later epoch.
        let clock = context.now.clock();
        let start = now(clock)?;
        for sample in samples.old.iter().chain(&samples.new) {
            if ticks(sample.queue.started(), &start) >= 30_000_000_000 {
                return Err("stale observation pair".into());
            }
        }
        let current = CostEvaluationContext {
            now: &start,
            ..*context
        };
        let request = StdReluctantReplanRequest {
            context: &current,
            ..request
        };
        let mut outputs = fixture::Outputs::default();

        let mut result = host.run_reluctant_replacement_to(
            &mut self.retained,
            request,
            &mut outputs,
            &mut std::io::sink(),
            &mut fixture::NoTimer,
            &mut work(),
        )?;
        let accepted = result.replacement_report.is_some();
        let projected = result
            .replacement_report
            .as_ref()
            .map(|report| project(facts.candidate(), report, &outputs))
            .transpose()?;
        drop(result.replacement_report.take());
        drop(outputs);
        let end = now(clock)?;
        let (rebuilt, cold_work) = self.rebuild(facts, policy, observations, &current)?;
        assert_eq!(format!("{:?}", result.decision), format!("{rebuilt:?}"));
        assert_eq!(accepted, rebuilt.recommends_replacement());
        let account = decision(&rebuilt)?;
        let row = json!({"case":"evaluation","label":label,"decision":account,
            "cold_work":cold_work,"installed_ns":ticks(&start,&end),"accepted":accepted});
        log.row(&row)?;
        eprintln!("{row}");
        projected
            .map(|(receipt, terminal)| {
                Ok(Sample {
                    receipt,
                    terminal,
                    queue: Box::new(
                        CostMeasuredDuration::measure(&start, &start, &mut work()).map_err(fail)?,
                    ),
                    service: Box::new(
                        CostMeasuredDuration::measure(&start, &end, &mut work()).map_err(fail)?,
                    ),
                })
            })
            .transpose()
    }
}

#[path = "matched.rs"]
mod matched;

fn exercise(
    host: &mut StdHost,
    e: &Evaluation<'_>,
    log: &mut Log,
    authored: &conduit_plot::ExpandedAuthoringPlot,
) -> Result<bool, Error> {
    // The original completion and definition are on disk before any decision.
    log.sync()?;
    let mut gates = Decisions::default();
    let noise = pairs_parts(
        host,
        e.costs.previous(),
        e.costs.candidate(),
        e.inputs,
        e.clock,
        log,
        true,
    )?;
    let quiet = e.with_request(&noise, COUNT, |request| {
        gates.decide(host, &noise, request, log, "short-burst")
    })?;
    // Timing is never an assertion. Even an unexpected early switch must
    // retain the actual first delivery and cannot trigger a second one.
    if let Some(first) = &quiet {
        log.execution("candidate/0", first)?;
    }
    let load = calibration(host, e, log)?;
    // Foreground histories cannot represent the other requests' costs.
    // Refusal must publish nothing and leave the retained gate usable.
    e.with_request(&load, COUNT, |mut request| {
        request.policy = request
            .policy
            .for_objective(ReplanObjective::IsolatedSerialThroughput, COUNT)
            .map_err(fail)?;
        let mut outputs = fixture::Outputs::default();
        let refusal = host
            .run_reluctant_replacement_to(
                &mut gates.retained,
                request,
                &mut outputs,
                &mut std::io::sink(),
                &mut fixture::NoTimer,
                &mut work(),
            )
            .unwrap_err();
        assert!(matches!(
            refusal.reason,
            StdReluctantReplanRefusal::Policy(ReluctantReplanRefusal::UnaccountedQueue)
        ));
        assert!(refusal.decision.is_none() && outputs.0.is_empty());
        eprintln!("throughput={:?} effects=0", refusal.reason);
        Ok(())
    })?;
    let sustained = e.with_request(&load, COUNT, |request| {
        gates.decide(host, &load, request, log, "sustained")
    })?;
    if let Some(first) = &sustained {
        log.execution("candidate/0", first)?;
    }
    assert!(quiet.is_none() || sustained.is_none());
    let first = quiet.or(sustained);
    let accepted = first.is_some();
    assert!(e
        .with_request(&load, COUNT, |r| gates.decide(
            host,
            &load,
            r,
            log,
            "reconsider"
        ))?
        .is_none());
    matched::compare_horizon(host, e, log, first)?;
    log.sync()?;
    loss(host, e, log, authored, &load, &mut gates.retained)?;
    Ok(accepted)
}

// Lose a real installed Back in a replacement disposable Std Boot. Never
// mutate a generation or pretend this is a live device hot-unplug.
fn loss(
    host: &mut StdHost,
    e: &Evaluation<'_>,
    log: &mut Log,
    authored: &conduit_plot::ExpandedAuthoringPlot,
    observations: &Pairs,
    gate: &mut ReluctantReplanGate,
) -> Result<(), Error> {
    let (old, new) = e.costs.gears();
    let boot: BootId = format!("{}/return", e.ad.boot_id.as_str()).into();
    let fresh = StdHost::new_with_composition(
        StdHostConfig {
            host_id: e.ad.host_id.clone(),
            boot_id: boot.clone(),
            offer_generation: OfferGeneration(2),
        },
        StdHostComposition::minimal(),
    );
    let mut ad = fresh.advertisement().clone();
    ad.capabilities.push(
        e.ad.capabilities
            .iter()
            .find(|c| c.capability_id == old.capability_id)
            .unwrap()
            .clone(),
    );
    ad.capabilities
        .sort_by(|a, b| a.capability_id.cmp(&b.capability_id));
    assert!(!ad
        .capabilities
        .iter()
        .any(|c| c.capability_id == new.capability_id));
    *host = StdHost::from_advertisement(ad)?;
    let mut outputs = fixture::Outputs::default();
    let refused = e.with_request(observations, COUNT, |request| {
        Ok(host
            .run_reluctant_replacement_to(
                gate,
                request,
                &mut outputs,
                &mut std::io::sink(),
                &mut fixture::NoTimer,
                &mut work(),
            )
            .unwrap_err())
    })?;
    assert!(matches!(
        refused.reason,
        StdReluctantReplanRefusal::CurrentOfferChanged
    ));
    assert!(refused.decision.is_none());
    let stale = host
        .run_external_plot_to(
            e.costs.candidate().fragments[0].clone(),
            e.inputs,
            &mut outputs,
            &mut std::io::sink(),
            &mut fixture::NoTimer,
        )
        .unwrap_err();
    assert!(outputs.0.is_empty());
    let missing = fixture::plan_on(host, authored, new.capability_id.clone()).unwrap_err();
    assert!(
        matches!(
            &missing,
            conduit_planner::PlannerError::UnknownCapability(_)
        ),
        "{missing:?}"
    );
    let recovery = fixture::plan_on(host, authored, old.capability_id.clone()).map_err(fail)?;
    assert!(verify_plan(&recovery));
    assert_ne!(recovery.plan_id, e.costs.previous().plan_id);
    assert_ne!(recovery.plan_id, e.costs.candidate().plan_id);
    assert_eq!(
        recovery.expanded_plot_id,
        e.costs.previous().expanded_plot_id
    );
    let row = json!({"case":"loss","gate":format!("{:?}",refused.reason),"old_fragment":stale,
        "missing_back":format!("{missing:?}"),"recovery":recovery.plan_id,"boot":boot});
    log.row(&row)?;
    eprintln!("{row}");
    // A separately authorized fresh pure input, never a retry of old output.
    let clock = identity(e.ad.host_id.clone(), boot)?;
    let next = submit(host, &recovery, &fixture::inputs(7), &clock, None)?;
    log.execution("new-boot", &next)?;
    Ok(())
}

#[path = "ledger.rs"]
mod ledger;

#[test]
fn measured_load_relief_and_loss_keep_one_chain_of_actual_outcomes() -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("observations.jsonl");
    let mut log = Log::new(&file)?;
    let unique = format!("{}/{}", std::process::id(), tick()?);
    let host: HostId = format!("host/lifecycle/{unique}").into();
    let boot: BootId = format!("boot/lifecycle/{unique}").into();
    let clock = identity(host.clone(), boot.clone())?;
    with_measurements(&mut log, host, boot, clock, usize::from(COUNT), exercise)?;
    log.sync()?;
    drop(log);
    ledger::verify(&file)
}
