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

impl Owner {
    pub(crate) fn apply_runtime_chat_action(
        &mut self,
        show: &conduit_face::MaskShow,
        interaction: &conduit_face::FaceInteraction,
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
        let BodyLiveForeAdmission::Accepted { sequence } =
            queue.submit_resident_chat_action(committed, &face, show, interaction)?
        else {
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
