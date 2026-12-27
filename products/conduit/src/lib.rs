//! Reusable public product entrances shared by packaged Conduit applications.

#[cfg(test)]
#[path = "../../../semantics/face/tests/common/mod.rs"]
mod mask_test_common;

#[cfg(target_os = "linux")]
pub mod creche;
#[cfg(target_os = "linux")]
mod hosted_numeric;
mod hosted_two_std;
#[cfg(target_os = "linux")]
mod numeric_face;
#[cfg(target_os = "linux")]
pub mod numeric_inspection;
mod plot_source;
mod product_execution;
pub mod source_check_worker;
pub mod todo_action_bridge;

use std::{io::Write, path::Path};

use conduit_core::{HostAdvertisement, LineOffer, Observation, Plan};

pub use hosted_two_std::{
    execute_hosted_two_std_plot, execute_hosted_two_std_plot_with_evidence,
    execute_hosted_two_std_tick_flow_with_evidence, HostedTwoHostExecution, RemoteKernelEvidence,
    TwoHostKernelEvidence, TwoHostLineTiming, TwoHostPhaseTiming,
};

/// Exact result of running authored source through the installed hosted Host.
pub struct HostedPlotExecution {
    pub authored_source: String,
    pub source_document_id: conduit_core::SourceDocumentId,
    pub checked_plot_id: conduit_core::CheckedPlotId,
    pub expanded_plot_id: conduit_core::ExpandedPlotId,
    pub plan: Plan,
    pub observations: Vec<Observation>,
    pub advertisements: Vec<HostAdvertisement>,
    pub line_offers: Vec<LineOffer>,
}

/// Check, expand, plan, admit, and execute one authored plot on the real local std Host.
///
/// This is the library-shaped equivalent of `conduit run`, retained so a native
/// application presenter does not create a second execution kernel or shell out
/// to an untyped compatibility entrance.
pub fn execute_hosted_plot(
    source: &str,
    output: &mut impl Write,
) -> Result<HostedPlotExecution, String> {
    execute_source(plot_source::parse(source)?, output, None, false)
}

/// File-based plot of [`execute_hosted_plot`], used by the installed CLI entrance.
pub fn execute_hosted_plot_file(
    path: &Path,
    output: &mut impl Write,
) -> Result<HostedPlotExecution, String> {
    execute_source(plot_source::load(path)?, output, None, false)
}

/// Execute with an explicit admitted Stop channel for standing Plots.
pub fn execute_hosted_plot_controlled(
    source: &str,
    output: &mut impl Write,
    control: &conduit_std_host::RunControl,
) -> Result<HostedPlotExecution, String> {
    execute_source(plot_source::parse(source)?, output, Some(control), false)
}

/// Recursively realize reviewed Backs and execute with an explicit Stop channel.
pub fn execute_hosted_plot_recursive_controlled(
    source: &str,
    output: &mut impl Write,
    control: &conduit_std_host::RunControl,
) -> Result<HostedPlotExecution, String> {
    execute_source(plot_source::parse(source)?, output, Some(control), true)
}

fn execute_source(
    source: plot_source::CanonicalSource,
    output: &mut impl Write,
    control: Option<&conduit_std_host::RunControl>,
    recursive: bool,
) -> Result<HostedPlotExecution, String> {
    CheckedHostedPlot::from_source(source, recursive)?.execute(output, control)
}

/// One immutable authored document and its canonical expansion under this
/// executable's static catalogs. Changing even a comment requires a new check.
/// Caller-owned and never serialized. No runtime, Plan, offer or grant survives.
pub struct CheckedHostedPlot {
    source: plot_source::CanonicalSource,
    plot: conduit_plot::ExpandedCanonicalPlot,
}

impl CheckedHostedPlot {
    /// Check one snapshot. Identical text can then be run with fresh Host
    /// admission each time, without sharing mutable compiler or runtime state.
    pub fn check(text: &str) -> Result<Self, String> {
        Self::from_source(plot_source::parse(text)?, false)
    }

    fn from_source(source: plot_source::CanonicalSource, recursive: bool) -> Result<Self, String> {
        let plot = if recursive {
            source.expand_entry_recursive()?
        } else {
            source.expand_entry()?
        };
        #[cfg(all(test, target_os = "linux"))]
        plot_source::measurement::mark("expand");
        Ok(Self { source, plot })
    }

    pub fn authored_source(&self) -> &str {
        &self.source.source
    }

    /// Run exactly this checked snapshot. Every invocation plans and reserves
    /// again. No alternate Source can be paired with the retained expansion.
    pub fn execute(
        &self,
        output: &mut impl Write,
        control: Option<&conduit_std_host::RunControl>,
    ) -> Result<HostedPlotExecution, String> {
        let Self { source, plot } = self;
        #[cfg(target_os = "linux")]
        if plot
            .gears
            .iter()
            .any(|g| g.kind_id.as_str() == "structured-info/result")
        {
            return hosted_numeric::execute(source.source.clone(), plot, control, output);
        }
        let mut context =
            product_execution::ProductExecutionContext::local_std_for_source(plot, source)?;
        let plan = context.plan(plot, None)?;
        let execution = match control {
            Some(control) => context.execute_attached(plan, output, control)?,
            None => context.execute(plan, output)?,
        };
        Ok(HostedPlotExecution {
            authored_source: source.source.clone(),
            source_document_id: plot.source_document_id.clone(),
            checked_plot_id: plot.checked_plot_id.clone(),
            expanded_plot_id: plot.expanded_plot_id.clone(),
            plan: execution.plan,
            observations: execution.observations,
            advertisements: execution.advertisements,
            line_offers: execution.line_offers,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_entrance_runs_the_same_real_hosted_plot_pipeline() {
        let mut output = Vec::new();
        let execution = execute_hosted_plot(
            "plot hosted-library {\n  words: text/literal(\"hello\")\n  change: text/upper\n  result: face/text(\"Message\")\n  words >> change >> result\n}.\n",
            &mut output,
        )
        .unwrap();
        assert!(String::from_utf8(output)
            .unwrap()
            .contains("\nMessage: HELLO\n"));
        assert!(!execution.plan.plan_id.as_str().is_empty());
        assert!(execution
            .observations
            .iter()
            .any(|observation| observation.active_play_id.is_some()));
    }

    #[test]
    fn two_host_entrance_retains_fragments_plays_line_and_delivery() {
        let mut output = Vec::new();
        let execution = execute_hosted_two_std_plot(
            "plot hello-across {\n  message: text/literal(\"hello across one Cord\")\n  show: face/text(\"Message\")\n  message >> show\n}\n",
            &mut output,
        )
        .unwrap();
        assert_eq!(execution.result, "hello across one Cord");
        assert_eq!(
            String::from_utf8(output).unwrap(),
            "hello across one Cord\n"
        );
        assert_ne!(execution.source_fragment_id, execution.sink_fragment_id);
        assert_ne!(
            execution.source_active_play_id,
            execution.sink_active_play_id
        );
        assert_eq!(execution.transferred_values, 1);
        assert!(!execution.line_id.as_str().is_empty());
    }
}
