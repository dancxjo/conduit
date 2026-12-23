use super::*;
use conduit_observatory::{render_replan, CostExplanationRefusal, ReplanExecution};

impl StdReluctantReplanOutcome {
    /// Historical operator evidence only. Never resubmit work during inspection.
    pub fn explain_replan(&self) -> Result<String, CostExplanationRefusal> {
        let evidence = self.replacement_report.as_ref().and_then(|report| {
            if report.observations.len() > STD_REPLAN_PREVIOUS_EVIDENCE_CAPACITY {
                return None;
            }
            let kernel = report.kernel.as_ref()?;
            let play = &kernel.active_play;
            if kernel.active_play_id != play.active_play_id
                || kernel.identity.plan_id != play.plan_id
                || kernel.identity.active_play_id != play.active_play_id
            {
                return None;
            }
            let mut signs = report
                .observations
                .iter()
                .filter(|o| matches!(o.kind, ObservationKind::PlanTerminal { .. }));
            let terminal = signs.next()?;
            signs
                .next()
                .is_none()
                .then_some(ReplanExecution::Report(play, terminal))
        });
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
