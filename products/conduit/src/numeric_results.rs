//! The local closed Value profile uses ordinary Play/Sign custody. Presentation
//! occurs only after the joined cohort and any requested artifacts validate.
#[cfg(test)]
use crate::plot_source::measurement;
use crate::report_artifact::{snapshot_from_execution, write_execution_artifacts, write_report};
use conduit_core::{Observation, Plan, TerminalDisposition};
use conduit_observatory::{
    CapabilityAvailability, ObservatorySnapshot, OfferFreshness, OperationalState, PlayReport,
};
use conduit_std_host::{
    InstalledNumericValues, NumericValuePolicy, RegionServiceConfig, RunControl,
};
use std::{
    io::{self, Write},
    path::Path,
};

pub(super) fn run(
    plot: &conduit_plot::ExpandedCanonicalPlot,
    report_path: Option<&Path>,
    directory: Option<&Path>,
    await_terminal: bool,
) -> Result<(), String> {
    let live = plot.completion == conduit_plot::PlotCompletionPolicy::Live;
    #[cfg(all(test, target_os = "linux"))]
    measurement::mark("expand");
    if live && await_terminal {
        return Err(
            "a standing closed Value Plot needs attached Stop or an authored completion period"
                .into(),
        );
    }
    let mut host = InstalledNumericValues::local(RegionServiceConfig::new(2))?;
    #[cfg(all(test, target_os = "linux"))]
    measurement::mark("host");
    let control = RunControl::default();
    let mut stdout = io::stdout().lock();
    let listener = live
        .then(|| crate::run_source::listen_for_stop(&mut stdout, &control))
        .transpose()?;
    let outcome = host.run_attached(
        plot,
        NumericValuePolicy::BalanceIndependentTransforms,
        &control,
    );
    let stopped = listener.map(|handle| handle.close()).transpose();
    // Preserve failed receipts for requested inspection, but never publish
    // ordinary output or retry an acknowledged presentation.
    let (run, retirement) = match outcome {
        Ok(run) => (run, Ok(())),
        Err(error) => {
            let reason = error.to_string();
            let conduit_std_host::NumericRunError::AfterPresentation(run) = error else {
                return Err(reason);
            };
            (*run, Err(reason))
        }
    };
    #[cfg(all(test, target_os = "linux"))]
    measurement::mark("run");
    #[cfg(test)]
    measurement::runtime(&run, plot);
    let steps = run.transform_steps();
    let retired = run.report.retirement;
    let play = retired.active_play.ok_or("missing retired Play")?;
    let plan = retired.plan.ok_or("missing retired Plan")?;
    let mut snapshot = snapshot_from_execution(
        vec![host.advertisement().clone()],
        vec![],
        vec![plan],
        run.observations,
    );
    if let ([retired], Some(steps)) = (snapshot.plays.as_mut_slice(), steps) {
        if steps.render(&snapshot.plans[0], retired).is_ok() {
            retired.linux_steps = Some(steps);
        }
    }
    // No offer for an initialized lane survives the Host's shutdown.
    for h in &mut snapshot.hosts {
        h.state = OperationalState::Stale;
        for c in &mut h.capabilities {
            c.freshness = OfferFreshness::Stale;
            c.availability = CapabilityAvailability::Unavailable;
        }
    }
    let output = render_report(&snapshot, false)?;
    #[cfg(all(test, target_os = "linux"))]
    measurement::mark("snapshot_render");
    if let Some(path) = report_path {
        write_report(path, &snapshot)?
    }
    #[cfg(all(test, target_os = "linux"))]
    measurement::mark("report_write");
    if let Some(dir) = directory {
        write_execution_artifacts(dir, &snapshot, &[play], &run.sign_identities, None)?
    }
    #[cfg(all(test, target_os = "linux"))]
    measurement::mark("artifacts");
    stopped?;
    retirement?;
    stdout
        .write_all(output.as_bytes())
        .map_err(|e| e.to_string())
}

pub(super) fn render_report(
    snapshot: &ObservatorySnapshot,
    inspect: bool,
) -> Result<String, String> {
    let view = if inspect {
        conduit::numeric_inspection::SpectrumFace::prepare(snapshot)?
    } else {
        conduit::numeric_inspection::completed(snapshot)?;
        None
    };
    let mut text = String::new();
    let mut ordinal = std::collections::BTreeMap::new();
    let mut seen = std::collections::BTreeSet::new();
    for sign in &snapshot.observations {
        if !matches!(
            sign.kind,
            conduit_core::ObservationKind::ValueAccepted { .. }
                | conduit_core::ObservationKind::ValuePresented { .. }
        ) {
            continue;
        }
        let Some(play) = snapshot
            .plays
            .iter()
            .find(|p| Some(&p.active_play_id) == sign.active_play_id.as_ref())
        else {
            continue;
        };
        let Some(plan) = snapshot.plans.iter().find(|p| p.plan_id == play.plan_id) else {
            continue;
        };
        if let Some((seq, face)) = crate::numeric_face::render(plan, sign)? {
            let next = ordinal.entry(&play.active_play_id).or_insert(0);
            if *next != seq || play.host_id != sign.host_id || play.boot_id != sign.boot_id {
                return Err("misordered or foreign presentation".into());
            }
            *next += 1;
            text.push_str(&face)
        } else if let Some(value) = render(plan, play, sign)? {
            if !seen.insert((&play.active_play_id, &sign.placement_id)) {
                return Err("duplicate numeric result observation".into());
            }
            text.push_str(&value)
        }
    }
    if let Some(view) = view {
        text.push_str("Retained spectrum receipts\n");
        for line in &view.linear().lines {
            text.push_str(line);
            text.push('\n');
        }
        for item in &view.face().text {
            text.push_str(&item.text);
            text.push('\n');
        }
    }
    Ok(text)
}

pub(super) fn render(
    plan: &Plan,
    play: &PlayReport,
    sign: &Observation,
) -> Result<Option<String>, String> {
    if let Some((_, text)) = crate::numeric_face::render(plan, sign)? {
        if sign.active_play_id.as_ref() != Some(&play.active_play_id)
            || play.host_id != sign.host_id
            || play.boot_id != sign.boot_id
            || play.plan_id != plan.plan_id
        {
            return Err("presentation belongs to a different Play".into());
        }
        return Ok(Some(text));
    }
    let Some(bins) = InstalledNumericValues::decode_result(plan, sign)? else {
        return Ok(None);
    };
    if play.terminal_disposition != Some(TerminalDisposition::Completed)
        || plan.completion_policy != conduit_core::PlanCompletionPolicy::SemanticCompletion
        || sign.active_play_id.as_ref() != Some(&play.active_play_id)
        || play.host_id != sign.host_id
        || play.boot_id != sign.boot_id
        || play.plan_id != plan.plan_id
    {
        return Err("numeric Value lacks a completed finite Play".into());
    }
    let gear = plan
        .fragments
        .iter()
        .flat_map(|p| &p.placements)
        .find(|p| Some(&p.placement_id) == sign.placement_id.as_ref())
        .ok_or("unknown Value placement")?;
    Ok(Some(format!("result {} {bins:?}\n", gear.gear_id.as_str())))
}

// Run the same source loader, routing and artifact writers as conduit run.
#[test]
fn spectra_command_stages() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../semantics/ai/examples/spectra.conduit"
    );
    let dir = std::env::temp_dir().join(format!("conduit-spectra-profile-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let report = dir.join("report.json");
    let signs = dir.join("signs");
    measurement::measure("command", || {
        crate::run_source::run_with_placements(
            path,
            None,
            Some(&report),
            Some(&signs),
            None,
            None,
            true,
        )
    })
    .unwrap();
    let snapshot: ObservatorySnapshot =
        serde_json::from_slice(&std::fs::read(report).unwrap()).unwrap();
    let rows = conduit::numeric_inspection::completed(&snapshot).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].label, "First");
    assert_eq!(rows[1].label, "Second");
    assert_eq!(rows[0].play, rows[1].play);
    for s in &snapshot.observations {
        assert!(signs
            .join(format!("sign-{}.json", s.sign_id.as_str()))
            .is_file());
    }
    std::fs::remove_dir_all(dir).unwrap();
}
