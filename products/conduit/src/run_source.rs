mod stop;
use crate::report_artifact::{snapshot_from_execution, write_execution_artifacts, write_report};
use crate::{
    body_product, numerical_run, plot_source, product_execution, route_artifact, thermostat_run,
};
use std::{io, path::Path};
pub(super) use stop::listen_for_stop;

pub(super) fn run_with_placements(
    path: &str,
    placements_path: Option<&str>,
    report_path: Option<&Path>,
    artifact_directory: Option<&Path>,
    routed_bytes: Option<usize>,
    body_path: Option<&Path>,
    await_terminal: bool,
) -> Result<(), String> {
    let source = plot_source::load(Path::new(path))?;
    if routed_bytes.is_some() {
        route_artifact::check_request(&source, artifact_directory)?;
    }
    if source
        .syntax
        .plots
        .last()
        .is_some_and(|plot| plot.name.text == "thermostat/main")
    {
        if routed_bytes.is_some() {
            return Err("routed capture is unavailable for stdin Body Plays".into());
        }
        let authoring = source.expand_entry_for_authoring()?;
        if placements_path.is_some() || body_path.is_some() {
            return Err("Thermostat stdin Play currently accepts local source without placement or Body overrides".into());
        }
        return thermostat_run::run(&source, &authoring, report_path, artifact_directory);
    }
    if source
        .syntax
        .plots
        .last()
        .is_some_and(|plot| plot.name.text == "quantity-projection/main")
    {
        if routed_bytes.is_some() {
            return Err("routed capture is unavailable for stdin Body Plays".into());
        }
        if placements_path.is_some() || body_path.is_some() {
            return Err(
                "numerical stdin Fore uses its exact local Source-selected Body Plan".into(),
            );
        }
        return numerical_run::run(&source, report_path, artifact_directory);
    }
    let plot = source.expand_entry()?;
    #[cfg(target_os = "linux")]
    if plot
        .gears
        .iter()
        .any(|g| g.kind_id.as_str() == "structured-info/result")
    {
        if placements_path.is_some() || body_path.is_some() || routed_bytes.is_some() {
            return Err(
                "closed numeric Values require local placement without Body or route overrides"
                    .into(),
            );
        }
        return crate::numeric_results::run(&plot, report_path, artifact_directory, await_terminal);
    }
    let body_product = body_path.map(body_product::prepare).transpose()?;
    let mut context = match body_product {
        Some(product) => product.context,
        None => product_execution::ProductExecutionContext::local_std_for_source(&plot, &source)?,
    };
    let plan = context.plan(&plot, placements_path)?;
    let completion_policy = plan.completion_policy;
    let mut stdout = io::stdout().lock();
    let control = route_artifact::control(&plan, routed_bytes)?;
    let input_thread =
        if completion_policy == conduit_core::PlanCompletionPolicy::Live && !await_terminal {
            // Refuse before prompting or consuming input, even for a live Plot.
            product_execution::require_local_dispatch(&plan)?;
            Some(listen_for_stop(&mut stdout, &control)?)
        } else {
            None
        };
    let outcome = if await_terminal && routed_bytes.is_none() {
        context.execute(plan, &mut stdout)
    } else {
        context.execute_attached(plan, &mut stdout, &control)
    };
    let stopped = input_thread.map(stop::Listener::close).transpose();
    let execution = outcome?;
    if report_path.is_some() || artifact_directory.is_some() {
        let snapshot = snapshot_from_execution(
            execution.advertisements,
            execution.line_offers,
            vec![execution.plan],
            execution.observations,
        );
        if let Some(report_path) = report_path {
            write_report(report_path, &snapshot)?;
        }
        if let Some(artifact_directory) = artifact_directory {
            write_execution_artifacts(
                artifact_directory,
                &snapshot,
                &execution.active_plays,
                &execution.sign_identities,
                route_artifact::selected(
                    routed_bytes,
                    execution.routed.as_deref(),
                    &source.source,
                )?,
            )?;
        }
    }
    stopped.map(drop)
}
