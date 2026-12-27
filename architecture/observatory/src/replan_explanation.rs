//! Historical operator view. Callers own authorization and supply retained
//! evidence from the same decision. Inspection never reevaluates the gate.
use super::{cost_explanation::BoundedText, CostExplanationRefusal as Refusal};
use alloc::string::String;
use conduit_core::{ActivePlayIdentity, Observation, ObservationKind};
use conduit_planner::resource_cost::{ReluctantReplanDecision, MAXIMUM_REPLAN_OBSERVATIONS};
use core::fmt::{self, Write};

pub enum ReplanExecution<'a> {
    Missing,
    Refused,
    Report(&'a ActivePlayIdentity, &'a Observation),
}

pub fn render_replan(
    decision: &ReluctantReplanDecision,
    execution: ReplanExecution<'_>,
) -> Result<String, Refusal> {
    if decision.observations.len() > MAXIMUM_REPLAN_OBSERVATIONS {
        return Err(Refusal::Extent);
    }
    let last = decision
        .observations
        .last()
        .ok_or(Refusal::NoRetainedDecision)?;
    if decision.previous_plan_id == decision.candidate_plan_id
        || (decision.keep_current.is_some() && !matches!(execution, ReplanExecution::Missing))
    {
        return Err(Refusal::InconsistentSelection);
    }
    let mut out = BoundedText(String::new());
    let render = |out: &mut BoundedText| -> fmt::Result {
        writeln!(
            out,
            "historical previous={} candidate={} evaluated={:?}",
            decision.previous_plan_id.as_str().escape_default(),
            decision.candidate_plan_id.as_str().escape_default(),
            decision.evaluated_at
        )?;
        for source in decision
            .observations
            .iter()
            .flat_map(|pair| [&pair.previous, &pair.candidate])
            .chain(&decision.replacement_sources)
        {
            if let Err(reason) = source.window.validate_at(&decision.evaluated_at) {
                return writeln!(
                    out,
                    "trigger=gap sign={} reason={reason:?}",
                    source.sign_id.as_str().escape_default()
                );
            }
        }
        let (minimum, maximum) = decision.policy.operations();
        writeln!(
            out,
            "objective={:?} operations={minimum}..={maximum} incumbent_queue_credit=none conditional_forecast",
            decision.policy.objective()
        )?;
        for account in &decision.observations {
            for (role, source) in [
                ("previous", &account.previous),
                ("candidate", &account.candidate),
            ] {
                writeln!(
                    out,
                    "{role} sign={} host={} boot={} generation={} implementation={} observed_ticks={} expiry_ticks={}",
                    source.sign_id.as_str().escape_default(),
                    source.host_id.as_str().escape_default(),
                    source.boot_id.as_str().escape_default(),
                    source.offer_generation.0,
                    source.implementation_id.as_str().escape_default(),
                    source.window.observed().ticks(),source.window.expires().ticks()
                )?;
            }
        }
        for source in &decision.replacement_sources {
            writeln!(
                out,
                "replacement_cost_sign={}",
                source.sign_id.as_str().escape_default()
            )?;
        }
        if let Some(reason) = decision.keep_current {
            return writeln!(out, "kept reason={reason:?} replacement=none");
        }
        writeln!(out, "recommended replacement")?;
        if let ReplanExecution::Refused = execution {
            return writeln!(out, "execution=refused delivery=unknown");
        }
        if let ReplanExecution::Report(play, sign) = execution {
            if let ObservationKind::PlanTerminal { disposition } = &sign.kind {
                if play.plan_id == decision.candidate_plan_id
                    && play.has_canonical_id()
                    && play.host_id == last.candidate.host_id
                    && play.boot_id == last.candidate.boot_id
                    && sign.plan_id.as_ref() == Some(&play.plan_id)
                    && sign.active_play_id.as_ref() == Some(&play.active_play_id)
                    && sign.host_id == play.host_id
                    && sign.boot_id == play.boot_id
                {
                    return writeln!(
                        out,
                        "play={} terminal_sign={} disposition={disposition:?}",
                        play.active_play_id.as_str().escape_default(),
                        sign.sign_id.as_str().escape_default()
                    );
                }
            }
        }
        writeln!(out, "terminal=gap")
    };
    render(&mut out).map_err(|_| Refusal::Extent)?;
    Ok(out.0)
}
