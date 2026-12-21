//! Bounded, provenance-bearing Body truth suitable for conversational projection.

use alloc::{string::String, vec::Vec};
use conduit_core::{
    ActivePlayId, HostId, LineAvailability, LineAvailabilitySign, Plan, PlanId, SignId,
};
use serde::{Deserialize, Serialize};

use crate::{
    Body, BodyId, BodyPlan, BodyState, HostPresenceState, HostPresenceTable, Wake, WakeId,
    WakePlanState,
};

pub const BODY_CONVERSATION_CONTEXT_VALUE_KIND: &str = "body/conversation-context@2";
pub const MAXIMUM_CONVERSATION_HOSTS: usize = crate::MAX_BODY_PARTS;
pub const MAXIMUM_CONVERSATION_PLOTS: usize = crate::MAX_BODY_PLOTS;
pub const MAXIMUM_CONVERSATION_LINES: usize = 32;
pub const MAXIMUM_CONVERSATION_SIGNS: usize = 16;
pub const MAXIMUM_BODY_DISPLAY_NAME_BYTES: usize = 128;
pub const MAXIMUM_BODY_CONVERSATION_CONTEXT_BYTES: usize = 32_768;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BodyConversationContextBasis {
    pub body_id: BodyId,
    pub wake_id: WakeId,
    pub wake_sequence: u64,
    pub revision: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BodyConversationHost {
    pub host_id: HostId,
    pub present: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BodyConversationLine {
    pub line_id: String,
    pub source_host_id: HostId,
    pub target_host_id: HostId,
    pub availability: Option<LineAvailability>,
    pub availability_sign_id: Option<SignId>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BodyConversationContext {
    pub schema: String,
    pub display_name: String,
    pub body_id: BodyId,
    pub wake_id: WakeId,
    pub wake_sequence: u64,
    pub basis: BodyConversationContextBasis,
    pub hosts: Vec<BodyConversationHost>,
    pub active_plots: Vec<String>,
    pub current_plan_id: Option<PlanId>,
    pub active_play_id: Option<ActivePlayId>,
    pub lines: Vec<BodyConversationLine>,
    pub recent_sign_ids: Vec<SignId>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BodyConversationContextRefusal {
    InvalidDisplayName,
    BodyNotAwake,
    WrongWake,
    WrongPresenceBody,
    WrongPlan,
    HostCapacityExceeded,
    PlotCapacityExceeded,
    LineCapacityExceeded,
    InvalidLine,
}

enum CurrentPlan<'a> {
    Plot(&'a Plan),
    Body(&'a BodyPlan),
}

impl<'a> CurrentPlan<'a> {
    fn id(&self) -> &PlanId {
        match self {
            Self::Plot(plan) => &plan.plan_id,
            Self::Body(plan) => &plan.plan_id,
        }
    }

    fn plot_plans(self) -> impl Iterator<Item = &'a Plan> {
        let (single, plots, masks) = match self {
            Self::Plot(plan) => (Some(plan), &[][..], &[][..]),
            Self::Body(plan) => (None, plan.plots.as_slice(), plan.mask_topologies.as_slice()),
        };
        single
            .into_iter()
            .chain(plots.iter().map(|plot| &plot.plan))
            .chain(
                masks
                    .iter()
                    .flat_map(|topology| &topology.chains)
                    .map(|chain| &chain.plan),
            )
    }
}

impl BodyConversationContext {
    pub fn from_current_truth(
        display_name: &str,
        body: &Body,
        wake: &Wake,
        presence: &HostPresenceTable,
        plan: Option<&Plan>,
        line_availability: &[LineAvailabilitySign],
    ) -> Result<Self, BodyConversationContextRefusal> {
        Self::from_current_truth_at_revision(
            display_name,
            body,
            wake,
            presence,
            plan,
            line_availability,
            0,
        )
    }

    pub fn from_current_truth_at_revision(
        display_name: &str,
        body: &Body,
        wake: &Wake,
        presence: &HostPresenceTable,
        plan: Option<&Plan>,
        line_availability: &[LineAvailabilitySign],
        revision: u64,
    ) -> Result<Self, BodyConversationContextRefusal> {
        Self::project(
            display_name,
            body,
            wake,
            Some(presence),
            plan.map(CurrentPlan::Plot),
            line_availability,
            revision,
        )
    }

    /// Project current conversation facts from the Wake's sealed Body Plan.
    pub fn from_current_body_plan_truth(
        display_name: &str,
        body: &Body,
        wake: &Wake,
        presence: &HostPresenceTable,
        plan: &BodyPlan,
        line_availability: &[LineAvailabilitySign],
        revision: u64,
    ) -> Result<Self, BodyConversationContextRefusal> {
        plan.validate_for_borrowed(wake)
            .map_err(|_| BodyConversationContextRefusal::WrongPlan)?;
        Self::project(
            display_name,
            body,
            wake,
            Some(presence),
            Some(CurrentPlan::Body(plan)),
            line_availability,
            revision,
        )
    }

    /// Project the aggregate Play authenticated by the retained startup evidence.
    /// A biography proves membership, but carries no live presence leases or Line observations.
    pub fn from_retained_startup(
        evidence: &crate::BodyBiographyEvidence,
        plan: &crate::BodyPlan,
        play: &crate::BodyPlayIdentity,
    ) -> Result<Self, BodyConversationContextRefusal> {
        evidence
            .startup_for_play(plan, play)
            .map_err(|_| BodyConversationContextRefusal::WrongPlan)?;
        let wake = evidence
            .wakes
            .iter()
            .find(|w| w.wake_id == play.wake_id)
            .ok_or(BodyConversationContextRefusal::WrongWake)?;
        let revision = wake
            .events
            .iter()
            .filter(|event| matches!(event, crate::WakeLifecycleEvent::PlayStarted { .. }))
            .count() as u64;
        Self::project(
            &evidence.friendly_name,
            &evidence.body,
            wake,
            None,
            Some(CurrentPlan::Body(plan)),
            &[],
            revision,
        )
    }

    fn project(
        display_name: &str,
        body: &Body,
        wake: &Wake,
        presence: Option<&HostPresenceTable>,
        plan: Option<CurrentPlan<'_>>,
        line_availability: &[LineAvailabilitySign],
        revision: u64,
    ) -> Result<Self, BodyConversationContextRefusal> {
        if display_name.is_empty() || display_name.len() > MAXIMUM_BODY_DISPLAY_NAME_BYTES {
            return Err(BodyConversationContextRefusal::InvalidDisplayName);
        }
        if body.state
            != (BodyState::Awake {
                wake_id: wake.wake_id.clone(),
            })
        {
            return Err(BodyConversationContextRefusal::BodyNotAwake);
        }
        if wake.body_id != body.body_id || wake.workload_revision != body.workload_revision {
            return Err(BodyConversationContextRefusal::WrongWake);
        }
        if let Some(presence) = presence {
            if presence.body_id != body.body_id {
                return Err(BodyConversationContextRefusal::WrongPresenceBody);
            }
            if presence.leases.len() > MAXIMUM_CONVERSATION_HOSTS {
                return Err(BodyConversationContextRefusal::HostCapacityExceeded);
            }
        }
        if wake.workset.len() > MAXIMUM_CONVERSATION_PLOTS {
            return Err(BodyConversationContextRefusal::PlotCapacityExceeded);
        }
        let playing = wake
            .plans
            .iter()
            .find(|candidate| candidate.state == WakePlanState::Playing);
        let (current_plan_id, active_play_id) = match (playing, plan.as_ref()) {
            (Some(current), Some(plan)) if &current.plan_id == plan.id() => {
                (Some(plan.id().clone()), current.active_play_id.clone())
            }
            (None, None) => (None, None),
            _ => return Err(BodyConversationContextRefusal::WrongPlan),
        };
        let mut lines = Vec::new();
        if let Some(plan) = plan {
            for admitted in plan
                .plot_plans()
                .flat_map(|plot| &plot.fragments)
                .flat_map(|fragment| fragment.connections.iter())
                .flat_map(|connection| connection.admitted_lines.iter())
            {
                if lines
                    .iter()
                    .any(|line: &BodyConversationLine| line.line_id == admitted.line_id.as_str())
                {
                    continue;
                }
                if lines.len() == MAXIMUM_CONVERSATION_LINES {
                    return Err(BodyConversationContextRefusal::LineCapacityExceeded);
                }
                let availability = line_availability.iter().rev().find(|sign| {
                    sign.line_id == admitted.line_id
                        && sign.binding_id == admitted.binding.binding_id
                });
                lines.push(BodyConversationLine {
                    line_id: admitted.line_id.as_str().into(),
                    source_host_id: admitted.binding.source.host_id.clone(),
                    target_host_id: admitted.binding.sink.host_id.clone(),
                    availability: availability.map(|sign| sign.availability),
                    availability_sign_id: availability.map(|sign| sign.sign_id.clone()),
                });
            }
        } else if !line_availability.is_empty() {
            return Err(BodyConversationContextRefusal::InvalidLine);
        }
        let mut signs: Vec<_> = wake
            .sign_ids
            .iter()
            .rev()
            .take(MAXIMUM_CONVERSATION_SIGNS)
            .cloned()
            .collect();
        signs.reverse();
        Ok(Self {
            schema: "conduit.body/conversation-context-value@2".into(),
            display_name: display_name.into(),
            body_id: body.body_id.clone(),
            wake_id: wake.wake_id.clone(),
            wake_sequence: wake.wake_sequence,
            basis: BodyConversationContextBasis {
                body_id: body.body_id.clone(),
                wake_id: wake.wake_id.clone(),
                wake_sequence: wake.wake_sequence,
                revision,
            },
            hosts: presence
                .into_iter()
                .flat_map(|table| &table.leases)
                .map(|lease| BodyConversationHost {
                    host_id: lease.host_id.clone(),
                    present: lease.state == HostPresenceState::Available,
                })
                .collect(),
            active_plots: wake
                .workset
                .plots()
                .iter()
                .map(|plot| plot.source_document_id.as_str().into())
                .collect(),
            current_plan_id,
            active_play_id,
            lines,
            recent_sign_ids: signs,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HostPresenceClock, HostPresenceClockScale};
    use alloc::{format, vec};
    use conduit_core::{CheckedPlotId, SignId, SourceDocumentId};

    fn awake(name: &str) -> (Body, Wake, HostPresenceTable) {
        let body = Body::born(
            SourceDocumentId::from(format!("source/{name}")),
            CheckedPlotId::from(format!("checked/{name}")),
            1,
            SignId::from(format!("sign/{name}/born")),
        )
        .unwrap();
        let (body, wake) = body
            .wake(4, SignId::from(format!("sign/{name}/wake")))
            .unwrap();
        let presence = HostPresenceTable::new(
            body.body_id.clone(),
            HostPresenceClock::new(
                "clock/body-chat".into(),
                HostPresenceClockScale::Milliseconds,
                1,
                0,
            )
            .unwrap(),
            30_000,
        )
        .unwrap();
        (body, wake, presence)
    }

    #[test]
    fn projection_binds_matching_current_body_wake_presence_and_canonical_bytes() {
        let (body, wake, presence) = awake("roseau");
        let context = BodyConversationContext::from_current_truth(
            "Roseau",
            &body,
            &wake,
            &presence,
            None,
            &[],
        )
        .unwrap();
        assert_eq!(context.wake_sequence, 4);
        assert_eq!(context.active_plots, vec!["source/roseau"]);
    }

    #[test]
    fn projection_binds_the_committed_body_plan_instead_of_an_individual_plot() {
        use crate::{BodyPlayIdentity, BodyPlotPlan};

        let (body, wake, presence) = awake("roseau");
        let resident = wake.workset.plots()[0].clone();
        let child = conduit_core::seal_plan(
            conduit_core::PlotIdentity {
                source_document_id: resident.source_document_id.clone(),
                checked_plot_id: resident.checked_plot_id.clone(),
                expanded_plot_id: "expanded/roseau".into(),
            },
            vec![],
        );
        let aggregate = BodyPlan::seal(
            &wake,
            vec![BodyPlotPlan {
                plot: resident,
                plan: child.clone(),
            }],
        )
        .unwrap();
        let waiting = wake
            .body_plan_ready(&aggregate, "sign/planned".into())
            .unwrap();
        let play = BodyPlayIdentity::bind(&aggregate, 1);
        let playing = waiting
            .body_play_started(&aggregate, &play, "sign/playing".into())
            .unwrap();
        assert_eq!(
            BodyConversationContext::from_current_truth(
                "Roseau",
                &body,
                &playing,
                &presence,
                Some(&child),
                &[],
            ),
            Err(BodyConversationContextRefusal::WrongPlan)
        );
        let project = |plan| {
            BodyConversationContext::from_current_body_plan_truth(
                "Roseau",
                &body,
                &playing,
                &presence,
                plan,
                &[],
                7,
            )
        };
        let context = project(&aggregate).unwrap();
        assert_eq!(context.current_plan_id.as_ref(), Some(&aggregate.plan_id));
        assert_eq!(context.active_play_id.as_ref(), Some(&play.active_play_id));
        assert_eq!(context.basis.revision, 7);
        let mut foreign = aggregate.clone();
        foreign.wake_id = awake("other").1.wake_id;
        assert_eq!(
            project(&foreign),
            Err(BodyConversationContextRefusal::WrongPlan)
        );
    }

    #[test]
    fn projection_refuses_presence_from_another_body() {
        let (body, wake, _) = awake("roseau");
        let (_, _, other_presence) = awake("other");
        assert_eq!(
            BodyConversationContext::from_current_truth(
                "Roseau",
                &body,
                &wake,
                &other_presence,
                None,
                &[]
            ),
            Err(BodyConversationContextRefusal::WrongPresenceBody)
        );
    }
}
