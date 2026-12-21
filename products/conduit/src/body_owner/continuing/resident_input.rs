//! Select the owner-bound resident input routes for one funded Body Play.
use super::{alarm_output, patchbay_receiver, Owner};
use conduit_body::{BodyPlan, BodyPlayIdentity, Wake};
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
    chime: Option<&conduit_core::AuthorityGrant>,
) -> Result<(), String> {
    let has_chat = sources.iter().any(|(_, plot)| {
        plot.expanded
            .gears
            .iter()
            .any(|gear| gear.kind_id.as_str() == conduit_chat::RESIDENT_CHAT_FACE_PUBLICATION_KIND)
    });
    if !has_chat {
        return owner.plan_workset_for_wake(sources, chime);
    }
    let body = owner.session.evidence().body_id.clone();
    owner.host.prepare_body_conversation_context(&body)?;
    let prior = owner.session.clone();
    owner.plan_workset_for_wake(sources, chime)?;
    let result = publish_wake_context(owner);
    if result.is_err() {
        owner.session = prior;
    }
    result
}

fn publish_wake_context(owner: &mut Owner) -> Result<(), String> {
    use conduit_body::{
        BodyConversationContext, HostPresenceClock, HostPresenceClockScale, HostPresenceTable,
    };
    let evidence = owner.session.evidence();
    let wake = &owner
        .session
        .realization()
        .ok_or("Chat Wake was not proposed")?
        .wake;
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
    let context = BodyConversationContext::from_current_truth(
        &evidence.friendly_name,
        &evidence.body,
        wake,
        &presence,
        None,
        &[],
    )
    .map_err(super::debug)?;
    owner.host.install_body_conversation_context(&context)
}

pub(super) fn prepare_chat(
    host: &StdHost,
    plan: &BodyPlan,
    control: RunControl,
) -> Result<Option<BodyLiveForeQueue>, String> {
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
    BodyLiveForeQueue::for_resident_chat_plan(&resident.plan, control).map(Some)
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
pub(crate) enum ResidentChatInput<'a> {
    Typed(&'a conduit_face::FaceInteraction),
    Recognized(&'a conduit_std_host::spoken_face_mask::SpokenChatAction),
}

impl<'a> From<&'a conduit_face::FaceInteraction> for ResidentChatInput<'a> {
    fn from(action: &'a conduit_face::FaceInteraction) -> Self {
        Self::Typed(action)
    }
}

impl<'a> From<&'a conduit_std_host::spoken_face_mask::SpokenChatAction> for ResidentChatInput<'a> {
    fn from(action: &'a conduit_std_host::spoken_face_mask::SpokenChatAction) -> Self {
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
        let (interaction, admission) = match input.into() {
            ResidentChatInput::Typed(action) => (
                action,
                queue.submit_resident_chat_action(committed, &face, show, action)?,
            ),
            ResidentChatInput::Recognized(action) => (
                action.interaction(),
                action.submit_to_resident_chat(committed, &face, show, queue)?,
            ),
        };
        let BodyLiveForeAdmission::Accepted { sequence } = admission else {
            return Err("resident Chat input queue is full".into());
        };
        self.runtime_face_updates = next_revision;
        Ok(serde_json::json!({
            "schema": "conduit.chat/installed-send-admission@1",
            "interaction_id": interaction.identity.as_str(),
            "active_play_id": self.current_play_id(),
            "queue_sequence": sequence,
        }))
    }
}
