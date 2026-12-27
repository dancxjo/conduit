use super::*;
use conduit_observatory::{render_replan, CostExplanationRefusal, ReplanExecution};

impl StdReluctantReplanOutcome {
    /// Historical operator evidence only. Never resubmit work during inspection.
    pub fn explain_replan(&self) -> Result<String, CostExplanationRefusal> {
        let evidence = self
            .replacement_report
            .as_ref()
            .and_then(|report| completed_value(report).ok())
            .map(|(play, terminal)| ReplanExecution::Report(play, terminal));
        if self.decision.keep_current.is_some() && self.replacement_report.is_some() {
            return Err(CostExplanationRefusal::InconsistentSelection);
        }
        render_replan(&self.decision, evidence.unwrap_or(ReplanExecution::Missing))
    }
}

impl StdReluctantReplanError {
    /// Adapter errors can follow external acceptance. Never infer non-delivery.
    pub fn explain_replan(&self) -> Result<String, CostExplanationRefusal> {
        let decision = self
            .decision
            .as_ref()
            .ok_or(CostExplanationRefusal::NoRetainedDecision)?;
        if !matches!(self.reason, StdReluctantReplanRefusal::Execution(_)) {
            return Err(CostExplanationRefusal::InconsistentSelection);
        }
        render_replan(decision, ReplanExecution::Refused)
    }
}
