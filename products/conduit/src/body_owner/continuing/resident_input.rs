//! Select the owner-bound resident input routes for one funded Body Play.
use super::{alarm_output, patchbay_receiver, Owner};
use conduit_body::{BodyPlan, BodyPlayIdentity, Wake};
use conduit_std_host::body_execution::spoken_encounter::PendingSpokenChat;
use conduit_std_host::{
    body_execution::{
        BodyFaceContributionObserver, BodyRunRequest, BodyStartedAcknowledgment,
        CommittedBodyStartup, ImageBodyRunReport,
    },
    BodyLiveForeAdmission, BodyLiveForeQueue, RunControl, StdHost, TimerAdapter,
};
use std::io::Write;

pub(super) fn plan(
    owner: &mut Owner,
    sources: &[(
        &crate::plot_source::CanonicalSource,
        &conduit_plot::ExpandedAuthoringPlot,
    )],
    wake_grants: &[(&str, conduit_core::AuthorityGrant)],
) -> Result<(), String> {
    let has_chat = sources.iter().any(|(_, plot)| {
        plot.expanded
            .gears
            .iter()
            .any(|gear| gear.kind_id.as_str() == conduit_chat::RESIDENT_CHAT_FACE_PUBLICATION_KIND)
    });
    if !has_chat {
        return owner.plan_workset_for_wake(sources, wake_grants);
    }
    let body = owner.session.evidence().body_id.clone();
    owner.host.prepare_body_conversation_context(&body)?;
    let prior = owner.session.clone();
    owner.plan_workset_for_wake(sources, wake_grants)?;
    let result = current_context(owner)
        .and_then(|context| owner.host.install_body_conversation_context(&context));
    if result.is_err() {
        owner.session = prior;
    }
    result
}

fn current_context(owner: &Owner) -> Result<conduit_body::BodyConversationContext, String> {
    use conduit_body::{
        BodyConversationContext, HostPresenceClock, HostPresenceClockScale, HostPresenceTable,
    };
    let evidence = owner.session.evidence();
    let realization = owner
        .session
        .realization()
        .ok_or("Chat Wake was not proposed")?;
    let wake = &realization.wake;
    let clock = HostPresenceClock::new(
        wake.wake_id.as_str().into(),
        HostPresenceClockScale::Milliseconds,
        1,
        0,
    )
    .map_err(super::debug)?;
    // Local planning has not admitted any carrier leases for this Wake.
    let presence =
        HostPresenceTable::new(evidence.body_id.clone(), clock, 30_000).map_err(super::debug)?;
    if let Some(play) = &realization.play {
        // Revision zero is the proposal. Publish the retained Play before
        // acknowledging startup or exposing the input queue to the owner.
        let context = BodyConversationContext::from_current_body_plan_truth(
            &evidence.friendly_name,
            &evidence.body,
            wake,
            &presence,
            &realization.plan,
            &[],
            1,
        )
        .map_err(super::debug)?;
        if context.active_play_id.as_ref() != Some(&play.active_play_id) {
            return Err("Chat context does not match the retained Body Play".into());
        }
        Ok(context)
    } else {
        BodyConversationContext::from_current_truth(
            &evidence.friendly_name,
            &evidence.body,
            wake,
            &presence,
            None,
            &[],
        )
        .map_err(super::debug)
    }
}

pub(super) struct PreparedChat {
    pub(super) queue: BodyLiveForeQueue,
    source: conduit_std_host::BodyConversationContextSource,
}

impl PreparedChat {
    pub(super) fn publish_started(&self, owner: &Owner) -> Result<(), String> {
        let context = current_context(owner)?;
        if context.active_play_id.is_none() {
            return Err("Chat startup requires a retained Body Play".into());
        }
        self.source.replace(&context).map_err(super::debug)?;
        Ok(())
    }
}

pub(super) fn prepare_chat(
    host: &StdHost,
    plan: &BodyPlan,
    control: RunControl,
) -> Result<Option<PreparedChat>, String> {
    let mut residents = plan.plots.iter().filter(|part| {
        part.plan.fragments.iter().any(|fragment| {
            fragment.placements.iter().any(|placement| {
                placement.implementation_id.as_str()
                    == conduit_std_offers::RESIDENT_CHAT_FACE_IMPLEMENTATION
            })
        })
    });
    let Some(resident) = residents.next() else {
        return Ok(None);
    };
    if residents.next().is_some() || host.image_identity().is_none() {
        return Err("resident Chat requires one selected local IMAGE route".into());
    }
    let source = host
        .body_conversation_context_source()
        .ok_or("resident Chat has no prepared context source")?;
    let queue = BodyLiveForeQueue::for_resident_chat_plan(&resident.plan, control)?;
    Ok(Some(PreparedChat { queue, source }))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run<W: Write, T: TimerAdapter>(
    host: &mut StdHost,
    request: BodyRunRequest<'_>,
    patchbay: Option<patchbay_receiver::PreparedPatchbay>,
    chat: Option<BodyLiveForeQueue>,
    alarm: Option<alarm_output::AlarmOutput>,
    output: &mut W,
    timer: &mut T,
    faces: &mut dyn BodyFaceContributionObserver,
    started: impl FnMut(&BodyPlayIdentity, &Wake) -> Result<Option<CommittedBodyStartup>, String>,
) -> Result<ImageBodyRunReport, String> {
    let mut started = started;
    let acknowledge = |play: &BodyPlayIdentity, wake: &Wake| {
        Ok(started(play, wake)?.map_or(
            BodyStartedAcknowledgment::LifecycleOnly,
            BodyStartedAcknowledgment::CommittedStartup,
        ))
    };
    if let Some(patchbay) = patchbay {
        let mut receiver = alarm_output::PatchbayOutput(patchbay.receiver, alarm);
        let first = &patchbay.queue;
        let pair;
        let queues = if let Some(chat) = chat.as_ref() {
            pair = [first, chat];
            &pair[..]
        } else {
            std::slice::from_ref(&first)
        };
        return host.run_selected_image_body_plan_with_live_input(
            request,
            queues,
            &mut receiver,
            output,
            timer,
            faces,
            acknowledge,
        );
    }
    if alarm.is_some() {
        return Err("resident Chat cannot receive a separate alarm output".into());
    }
    let chat = chat
        .as_ref()
        .ok_or("resident input has no selected queue")?;
    host.run_selected_image_body_plan_with_resident_chat_to(
        request,
        chat,
        output,
        timer,
        faces,
        acknowledge,
    )
}

/// Only the spoken Mask can pair an interaction with its qualified recognition.
/// A plain interaction never acquires recognition provenance from its text.
#[expect(
    clippy::large_enum_variant,
    reason = "move one bounded recognized action inline without a heap allocation per turn"
)]
pub(crate) enum ResidentChatInput<'a> {
    Typed(&'a conduit_face::FaceInteraction),
    Recognized(PendingSpokenChat<'a>),
}

impl<'a> From<&'a conduit_face::FaceInteraction> for ResidentChatInput<'a> {
    fn from(action: &'a conduit_face::FaceInteraction) -> Self {
        Self::Typed(action)
    }
}

impl<'a> From<PendingSpokenChat<'a>> for ResidentChatInput<'a> {
    fn from(action: PendingSpokenChat<'a>) -> Self {
        Self::Recognized(action)
    }
}

impl Owner {
    pub(crate) fn apply_runtime_chat_action<'a>(
        &mut self,
        show: &conduit_face::MaskShow,
        input: impl Into<ResidentChatInput<'a>>,
    ) -> Result<serde_json::Value, String> {
        let face = self.local_face_snapshot()?;
        let next_revision = self
            .runtime_face_updates
            .checked_add(1)
            .ok_or("Body Face revision exhausted")?;
        let queue = self
            .runtime_chat
            .as_ref()
            .ok_or("Chat has no current input route")?;
        let committed = self
            .current_chat_contribution()?
            .ok_or("Chat has no current publication")?;
        let recognized;
        let typed_turn;
        let (interaction, admission, turn) = match input.into() {
            ResidentChatInput::Typed(action) => {
                let (admission, identity) =
                    queue.submit_resident_chat_action_with_turn(committed, &face, show, action)?;
                typed_turn = identity;
                (action, admission, typed_turn.as_str())
            }
            ResidentChatInput::Recognized(pending) => {
                let (action, admission) =
                    pending.submit(&self.session, committed, &face, show, queue)?;
                recognized = action;
                (
                    recognized.interaction(),
                    admission,
                    recognized.message().turn_identity.as_str(),
                )
            }
        };
        let BodyLiveForeAdmission::Accepted { sequence } = admission else {
            return Err("resident Chat input queue is full".into());
        };
        self.runtime_face_updates = next_revision;
        Ok(serde_json::json!({
            "schema": "conduit.chat/installed-send-admission@1",
            "interaction_id": interaction.identity.as_str(),
            "turn_identity": turn,
            "active_play_id": self.current_play_id(),
            "queue_sequence": sequence,
        }))
    }
}
