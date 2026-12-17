//! Bounded, provenance-bearing Body truth suitable for conversational projection.

use alloc::{string::String, vec::Vec};
use conduit_core::{
    ActivePlayId, HostId, LineAvailability, LineAvailabilitySign, Plan, PlanId, SignId,
};
use serde::{Deserialize, Serialize};

use crate::{
    Body, BodyId, BodyLifecycleRealization, BodyState, HostPresenceState, HostPresenceTable, Wake,
    WakeId, WakePlanState,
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
            plan.map(|plan| &plan.plan_id),
            plan,
            line_availability,
            revision,
        )
    }

    /// Project the Body-wide committed Plan, including its resident and Mask Lines.
    /// An absent presence table leaves Host availability unobserved.
    pub fn from_current_realization(
        display_name: &str,
        body: &Body,
        realization: &BodyLifecycleRealization,
        presence: Option<&HostPresenceTable>,
        line_availability: &[LineAvailabilitySign],
        revision: u64,
    ) -> Result<Self, BodyConversationContextRefusal> {
        let BodyLifecycleRealization { wake, plan, play } = realization;
        let play = play
            .as_ref()
            .ok_or(BodyConversationContextRefusal::WrongPlan)?;
        if plan.validate_for_borrowed(wake).is_err()
            || !play.validate_for_borrowed(plan)
            || !wake.plans.iter().any(|current| {
                current.state == WakePlanState::Playing
                    && current.plan_id == play.plan_id
                    && current.active_play_id.as_ref() == Some(&play.active_play_id)
            })
        {
            return Err(BodyConversationContextRefusal::WrongPlan);
        }
        let plans = plan.plots.iter().map(|resident| &resident.plan).chain(
            plan.mask_topologies
                .iter()
                .flat_map(|topology| topology.chains.iter().map(|chain| &chain.plan)),
        );
        Self::project(
            display_name,
            body,
            wake,
            presence,
            Some(&plan.plan_id),
            plans,
            line_availability,
            revision,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn project<'a>(
        display_name: &str,
        body: &Body,
        wake: &Wake,
        presence: Option<&HostPresenceTable>,
        plan_id: Option<&PlanId>,
        plans: impl IntoIterator<Item = &'a Plan>,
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
        if presence.is_some_and(|table| table.body_id != body.body_id) {
            return Err(BodyConversationContextRefusal::WrongPresenceBody);
        }
        if presence.is_some_and(|table| table.leases.len() > MAXIMUM_CONVERSATION_HOSTS) {
            return Err(BodyConversationContextRefusal::HostCapacityExceeded);
        }
        if wake.workset.len() > MAXIMUM_CONVERSATION_PLOTS {
            return Err(BodyConversationContextRefusal::PlotCapacityExceeded);
        }
        let playing = wake
            .plans
            .iter()
            .find(|candidate| candidate.state == WakePlanState::Playing);
        let (current_plan_id, active_play_id) = match (playing, plan_id) {
            (Some(current), Some(plan_id)) if &current.plan_id == plan_id => {
                (Some(plan_id.clone()), current.active_play_id.clone())
            }
            (None, None) => (None, None),
            _ => return Err(BodyConversationContextRefusal::WrongPlan),
        };
        let mut lines = Vec::new();
        if plan_id.is_some() {
            for admitted in plans
                .into_iter()
                .flat_map(|plan| &plan.fragments)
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
