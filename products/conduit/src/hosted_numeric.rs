//! Library execution of explicitly retained Values. Never route an already
//! sealed Plan through a different worker inventory or retry after refusal.
use crate::HostedPlotExecution;
use conduit_std_host::{
    InstalledNumericValues, NumericValuePolicy, RegionServiceConfig, RunControl,
};

pub(super) fn execute(
    source: String,
    plot: &conduit_plot::ExpandedCanonicalPlot,
    control: Option<&RunControl>,
    output: &mut impl std::io::Write,
) -> Result<HostedPlotExecution, String> {
    let mut host = InstalledNumericValues::local(RegionServiceConfig::new(2))?;
    #[cfg(test)]
    crate::plot_source::measurement::mark("host");
    let policy = NumericValuePolicy::BalanceIndependentTransforms;
    let run = match control {
        Some(stop) => host.run_attached(plot, policy, stop),
        None => host.run_expanded(plot, policy, &RunControl::default()),
    }
    .map_err(|e| e.to_string())?;
    #[cfg(test)]
    crate::plot_source::measurement::mark("run");
    #[cfg(test)]
    crate::plot_source::measurement::runtime(&run, plot);
    let plan = run
        .report
        .retirement
        .plan
        .ok_or("missing retired numeric Plan")?;
    let mut text = String::new();
    for sign in &run.observations {
        if let Some((_, face)) = crate::numeric_face::render(&plan, sign)? {
            text.push_str(&face)
        }
    }
    output
        .write_all(text.as_bytes())
        .map_err(|e| e.to_string())?;
    Ok(HostedPlotExecution {
        authored_source: source,
        source_document_id: plot.source_document_id.clone(),
        checked_plot_id: plot.checked_plot_id.clone(),
        expanded_plot_id: plot.expanded_plot_id.clone(),
        plan,
        observations: run.observations,
        advertisements: vec![run.advertisement],
        line_offers: vec![],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_core::{ObservationKind, TerminalDisposition};
    use conduit_std_host::RunControlRequestId;
    use std::collections::BTreeMap;
    #[test]
    fn owned_numeric_source_through_hosted_product() {
        let mut source = String::from("plot spectra {\n");
        for (id, value) in [("left", "1.0"), ("right", "0.25")] {
            let input = std::iter::once(value)
                .chain(std::iter::repeat_n("0.0", 319))
                .collect::<Vec<_>>()
                .join(", ");
            source.push_str(&format!(" {id}-input: structured-info/literal(value = [{input}])\n {id}-transform: numeric/real-dft320\n {id}: structured-info/result\n {id}-input.value >> {id}-transform.value\n {id}-transform.result >> {id}.value\n"));
        }
        source.push_str("}.\n");
        let mut output = Vec::new();
        let start = std::time::Instant::now();
        let retained = crate::CheckedHostedPlot::check(&source).unwrap();
        let cold = start.elapsed();
        let execution = retained.execute(&mut output, None).unwrap();
        println!(
            "snapshot cold_check_ns={} total_ns={}",
            cold.as_nanos(),
            start.elapsed().as_nanos()
        );
        assert_eq!(retained.authored_source(), source);
        assert_eq!(execution.authored_source, source);
        assert!(matches!(
            execution.observations.last().unwrap().kind,
            ObservationKind::PlanTerminal {
                disposition: TerminalDisposition::Completed
            }
        ));
        let mut results = BTreeMap::new();
        for sign in &execution.observations {
            if let Some(value) =
                InstalledNumericValues::decode_result(&execution.plan, sign).unwrap()
            {
                assert!(results
                    .insert(sign.placement_id.clone().unwrap(), value)
                    .is_none());
            }
        }
        assert_eq!(
            execution.plan.source_document_id,
            execution.source_document_id
        );
        assert_eq!(execution.plan.checked_plot_id, execution.checked_plot_id);
        assert_eq!(execution.plan.expanded_plot_id, execution.expanded_plot_id);
        let part = &execution.plan.fragments[0];
        assert_eq!(
            part.offer_generation,
            execution.advertisements[0].offer_generation
        );
        assert_eq!(results.len(), 2);
        let mut boots = std::collections::BTreeSet::from([part.boot_id.clone()]);
        for pass in 0..6 {
            let begin = std::time::Instant::now();
            let checked = crate::CheckedHostedPlot::check(&source).unwrap();
            let checked_after = begin.elapsed();
            let rechecked = checked.execute(&mut output, None).unwrap();
            let total = begin.elapsed();
            let begin = std::time::Instant::now();
            let reused = retained.execute(&mut output, None).unwrap();
            println!(
                "snapshot pass={pass} check_ns={} full_ns={} reused_ns={}",
                checked_after.as_nanos(),
                total.as_nanos(),
                begin.elapsed().as_nanos()
            );
            for fresh in [rechecked, reused] {
                assert!(boots.insert(fresh.plan.fragments[0].boot_id.clone()));
                assert_ne!(execution.plan.plan_id, fresh.plan.plan_id);
                assert_eq!(fresh.source_document_id, execution.source_document_id);
                assert_eq!(fresh.checked_plot_id, execution.checked_plot_id);
                assert_eq!(fresh.expanded_plot_id, execution.expanded_plot_id);
                assert_eq!(fresh.observations.len(), 3);
                for sign in &fresh.observations[..2] {
                    let value = InstalledNumericValues::decode_result(&fresh.plan, sign)
                        .unwrap()
                        .unwrap();
                    assert_eq!(
                        value.map(f32::to_bits),
                        results[sign.placement_id.as_ref().unwrap()].map(f32::to_bits)
                    );
                    assert!(InstalledNumericValues::decode_result(&execution.plan, sign).is_err());
                }
            }
        }
        let changed = source.replacen("0.25", "0.50", 1);
        let different = crate::CheckedHostedPlot::check(&changed)
            .unwrap()
            .execute(&mut output, None)
            .unwrap();
        assert_ne!(different.source_document_id, execution.source_document_id);
        assert_ne!(different.expanded_plot_id, execution.expanded_plot_id);
        assert!(crate::CheckedHostedPlot::check(
            &source.replace("numeric/real-dft320", "numeric/foreign")
        )
        .is_err());
        let standing = source.replace("}.", "}");
        let live = crate::execute_hosted_plot(&standing, &mut output).unwrap();
        assert_eq!(live.observations.len(), 2);
        assert!(live
            .observations
            .iter()
            .all(|s| matches!(s.kind, ObservationKind::ValueAccepted { .. })));
        let checked = &retained.plot;
        let mut stale = checked.clone();
        stale.gears[0].kind_contract_revision = "unreviewed".into();
        let mut probe = InstalledNumericValues::local(RegionServiceConfig::new(1)).unwrap();
        assert!(probe
            .run_expanded(
                &stale,
                NumericValuePolicy::MinimumBacking,
                &RunControl::default()
            )
            .is_err());
        std::thread::scope(|scope| {
            let stop = RunControl::default();
            let waiter = stop.clone();
            let plot = crate::CheckedHostedPlot::check(&standing).unwrap().plot;
            let thread = scope.spawn(move || {
                probe.run_attached(&plot, NumericValuePolicy::MinimumBacking, &waiter)
            });
            let ready = stop.wait_until_quiescent(std::time::Duration::from_secs(10));
            stop.request_stop(RunControlRequestId::new("after-drain").unwrap())
                .unwrap();
            let run = thread.join().unwrap().unwrap();
            assert!(ready);
            assert!(run.results.is_empty());
            assert_eq!(run.observations.len(), 1);
            assert!(matches!(
                run.observations[0].kind,
                ObservationKind::PlanTerminal {
                    disposition: TerminalDisposition::Cancelled { .. }
                }
            ));
            assert!(run
                .report
                .retirement
                .workers
                .iter()
                .all(|w| w.cancellation == Some(Ok(()))));
        });
        assert_eq!(checked.expanded_plot_id, execution.expanded_plot_id);
        let mut retained = InstalledNumericValues::local(RegionServiceConfig::new(2)).unwrap();
        for sequence in 0..6 {
            let policy = if sequence % 2 == 0 {
                NumericValuePolicy::MinimumBacking
            } else {
                NumericValuePolicy::BalanceIndependentTransforms
            };
            let begin = std::time::Instant::now();
            let other = retained
                .run_expanded(checked, policy, &RunControl::default())
                .unwrap();
            let elapsed = begin.elapsed();
            let receipt = &other.report.retirement;
            let plan = receipt.plan.as_ref().unwrap();
            assert_eq!(plan.source_document_id, execution.source_document_id);
            assert_eq!(plan.checked_plot_id, execution.checked_plot_id);
            assert_eq!(plan.expanded_plot_id, execution.expanded_plot_id);
            assert_eq!(
                receipt.active_play.as_ref().unwrap().play_sequence,
                sequence
            );
            assert_eq!(other.results.len(), results.len());
            for (id, value) in &results {
                assert_eq!(value.map(f32::to_bits), other.results[id].map(f32::to_bits));
            }
            println!(
                "hosted_checked lanes={} elapsed_ns={} drive_ns={} plan={} stages={:?}",
                receipt.workers.len(),
                elapsed.as_nanos(),
                other.report.timing.drive.as_nanos(),
                plan.plan_id.as_str(),
                other.report.timing
            );
        }
        for (id, value) in results {
            let gear = part
                .placements
                .iter()
                .find(|p| p.placement_id == id)
                .unwrap();
            let expected = match gear.gear_id.as_str() {
                "spectra/left" => 1.,
                "spectra/right" => 0.25,
                _ => panic!("foreign receipt"),
            };
            assert!(value
                .as_chunks::<2>()
                .0
                .iter()
                .all(|&bin| bin == [expected, 0.]));
        }
        let stop = RunControl::default();
        let id = RunControlRequestId::new("stop").unwrap();
        stop.request_stop(id.clone()).unwrap();
        let retained_stop = crate::CheckedHostedPlot::check(&source).unwrap();
        let stopped = retained_stop.execute(&mut output, Some(&stop)).unwrap();
        assert_eq!(stop.accepted_stop_request(), Some(id));
        assert_eq!(stopped.observations.len(), 1);
        assert!(matches!(
            stopped.observations[0].kind,
            ObservationKind::PlanTerminal {
                disposition: TerminalDisposition::Cancelled { .. }
            }
        ));
        assert!(output.is_empty());
        let mixed=standing.replace("}\n"," message: text/literal(\"unchanged\")\n show: face/text(\"Result\")\n message >> show\n}\n");
        let refused = crate::execute_hosted_plot(&mixed, &mut output)
            .err()
            .unwrap();
        assert!(refused.contains("unowned numeric operation"), "{refused}");
        assert!(output.is_empty());
        let normal=crate::execute_hosted_plot("plot message {\n words: text/literal(\"structured-info/result\")\n show: face/text(\"Message\")\n words >> show\n}.\n",&mut output).unwrap();
        assert!(normal
            .observations
            .iter()
            .all(|s| InstalledNumericValues::decode_result(&normal.plan, s)
                .unwrap()
                .is_none()));
        assert!(String::from_utf8(output)
            .unwrap()
            .contains("Message: structured-info/result"));
    }
}

#[test]
fn spectra_checked_reuse() {
    use crate::{plot_source::measurement::measure, CheckedHostedPlot};
    const SRC: &str = include_str!("../../../semantics/ai/examples/spectra.conduit");
    let retained = measure("initial_check", || CheckedHostedPlot::check(SRC)).unwrap();
    let mut expected = Vec::new();
    let first = measure("initial_run", || retained.execute(&mut expected, None)).unwrap();
    assert_eq!(first.observations.len(), 5);
    let mut boots = std::collections::BTreeSet::from([first.plan.fragments[0].boot_id.clone()]);
    for pass in 0..6 {
        for fresh in [pass % 2 == 0, pass % 2 != 0] {
            let mut output = Vec::new();
            let run = measure(&format!("pass={pass} fresh={fresh}"), || {
                if fresh {
                    CheckedHostedPlot::check(SRC)?.execute(&mut output, None)
                } else {
                    retained.execute(&mut output, None)
                }
            })
            .unwrap();
            assert_eq!(first.source_document_id, run.source_document_id);
            assert_eq!(first.checked_plot_id, run.checked_plot_id);
            assert_eq!(first.expanded_plot_id, run.expanded_plot_id);
            assert_eq!(output, expected);
            assert!(boots.insert(run.plan.fragments[0].boot_id.clone()));
            assert!(run
                .observations
                .iter()
                .map(|s| &s.kind)
                .eq(first.observations.iter().map(|s| &s.kind)));
        }
    }
}
