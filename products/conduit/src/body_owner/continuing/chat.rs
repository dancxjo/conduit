//! The installed owner's bounded route for delivered native Chat Faces.
use super::{alarm_output, patchbay_receiver, Owner};
use conduit_body::{BodyPlan, BodyPlayIdentity, Wake};
use conduit_core::{ConnectionTrack, PortDirection, PortId, PortTemporal};
use conduit_face::{Face, FaceContributionBasis, FaceFragment, FaceInteraction, MaskShow};
use conduit_std_host::{
    body_execution::{
        BodyForeOutputAdapter, ChatInteractionHost, PatchbayInteractionHost, PreparedChatReceipts,
    },
    BodyLiveForeAdmission, BodyLiveForeQueue, ExternalForeDelivery, RunControl, StdHost,
};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    mpsc::{self, Receiver, SyncSender, TryRecvError},
    Arc,
};

pub(in super::super) struct RetainedChat {
    play: BodyPlayIdentity,
    pub(in super::super) fragment: FaceFragment,
    receipts: Option<PreparedChatReceipts>,
    revision: u64,
}

pub(super) struct ChatOwner {
    play: BodyPlayIdentity,
    basis: FaceContributionBasis,
    incoming: Receiver<ExternalForeDelivery>,
    output_credit: Arc<AtomicUsize>,
    receipts: PreparedChatReceipts,
}

pub(super) struct ChatWorker {
    pub(super) queue: BodyLiveForeQueue,
    port: PortId,
    outgoing: SyncSender<ExternalForeDelivery>,
    output_credit: Arc<AtomicUsize>,
    receipts: PreparedChatReceipts,
    next: u64,
    pub(super) patchbay: Option<patchbay_receiver::PatchbayReceiver>,
    pub(super) alarm: Option<alarm_output::AlarmOutput>,
}

pub(super) fn prepare(
    host: &StdHost,
    wake: &Wake,
    plan: &BodyPlan,
    control: RunControl,
) -> Result<Option<(ChatOwner, ChatWorker)>, String> {
    let mut submit = plan.plots.iter().flat_map(|part| {
        part.plan.fragments.iter().flat_map(move |fragment| {
            fragment.placements.iter().filter_map(move |gear| {
                (gear.implementation_id.as_str()
                    == conduit_std_offers::NATIVE_CHAT_SUBMIT_IMPLEMENTATION)
                    .then_some((part, fragment, gear))
            })
        })
    });
    let Some((part, fragment, gear)) = submit.next() else {
        return Ok(None);
    };
    if submit.next().is_some()
        || host.image_identity().is_none()
        || fragment.host_id != host.advertisement().host_id
        || fragment.boot_id != host.advertisement().boot_id
        || fragment.offer_generation != host.advertisement().offer_generation
    {
        return Err("resident Chat requires one native submit on the selected IMAGE".into());
    }
    let play = host.prospective_body_play(wake, plan)?;
    let mut outputs = fragment.fore_ports.iter().filter(|port| {
        port.direction == PortDirection::Output && port.track == ConnectionTrack::Payload
    });
    let Some(port) = outputs.next() else {
        return Err("resident Chat has no selected Face output Fore".into());
    };
    if outputs.next().is_some()
        || port.value_kind.as_str() != conduit_face::FACE_VALUE_KIND
        || port.gear_port_id.as_str() != "face"
        || port.temporal != (PortTemporal::Flow { closes: true })
        || port.selected_line.is_some()
        || port.abnormal_kind.is_some()
        || port.item_capacity == 0
        || !fragment.placements.iter().any(|state| {
            state.placement_id == port.placement_id
                && matches!(
                    state.implementation_id.as_str(),
                    conduit_std_offers::NATIVE_CHAT_STATE_IMPLEMENTATION
                        | conduit_std_offers::NATIVE_CHAT_AUTHORED_STATE_IMPLEMENTATION
                )
        })
    {
        return Err("resident Chat output differs from its selected native Face Fore".into());
    }
    let maximum = u16::try_from(conduit_face::MAX_RETAINED_INTERACTION_EVIDENCE)
        .map_err(|_| "resident Chat evidence count exceeds finite Fore admission")?;
    let queue = BodyLiveForeQueue::for_face_interaction_plan(
        &part.plan,
        &gear.placement_id,
        control,
        maximum,
    )?;
    let receipts = PreparedChatReceipts::prepare(
        queue.clone(),
        &format!("{}/chat", play.active_play_id.as_str()),
    )?;
    let capacity = usize::from(port.item_capacity);
    let (outgoing, incoming) = mpsc::sync_channel(capacity);
    let output_credit = Arc::new(AtomicUsize::new(capacity));
    let basis = FaceContributionBasis {
        checked_plot_id: part.plot.checked_plot_id.clone(),
        plan_id: play.plan_id.clone(),
        active_play_id: play.active_play_id.clone(),
        required_interaction_context: None,
    };
    Ok(Some((
        ChatOwner {
            play,
            basis,
            incoming,
            output_credit: output_credit.clone(),
            receipts: receipts.clone(),
        },
        ChatWorker {
            queue,
            port: port.front_port_id.clone(),
            outgoing,
            output_credit,
            receipts,
            next: 0,
            patchbay: None,
            alarm: None,
        },
    )))
}

impl BodyForeOutputAdapter for ChatWorker {
    fn output_has_credit(&self, port: &PortId, track: ConnectionTrack) -> bool {
        port != &self.port
            || track != ConnectionTrack::Payload
            || self.output_credit.load(Ordering::Acquire) > 0
    }

    fn accepts_patchbay_fore_output(&self) -> bool {
        true
    }

    fn chat_interaction_host(&mut self) -> Option<&mut dyn ChatInteractionHost> {
        Some(&mut self.receipts)
    }

    fn patchbay_interaction_host(&mut self) -> Option<&mut dyn PatchbayInteractionHost> {
        self.patchbay
            .as_mut()
            .and_then(|receiver| receiver.patchbay_interaction_host())
    }

    fn deliver(&mut self, output: &ExternalForeDelivery) -> Result<(), String> {
        if output.front_port_id != self.port {
            return self
                .alarm
                .as_mut()
                .ok_or("unselected resident Chat output")?
                .deliver(output);
        }
        if output.track == ConnectionTrack::NormalClose {
            return Ok(());
        }
        if output.track != ConnectionTrack::Payload
            || output.sequence != self.next
            || output.value_kind.as_str() != conduit_face::FACE_VALUE_KIND
        {
            return Err(
                "resident Chat Face output differs from its admitted route or order".into(),
            );
        }
        Ok(())
    }

    fn observe_delivered(&mut self, output: &ExternalForeDelivery) -> Result<(), String> {
        if output.front_port_id != self.port || output.track != ConnectionTrack::Payload {
            return Ok(());
        }
        // The sole worker reserves credit before the receiver can return it.
        self.output_credit.fetch_sub(1, Ordering::AcqRel);
        self.outgoing
            .try_send(output.clone())
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) => {
                    "resident Chat Face owner is under pressure".to_string()
                }
                mpsc::TrySendError::Disconnected(_) => {
                    "resident Chat Face owner is unavailable".to_string()
                }
            })?;
        self.next = self
            .next
            .checked_add(1)
            .ok_or("resident Chat Face order exhausted")?;
        Ok(())
    }
}

impl ChatOwner {
    pub(super) fn progress(&self, owner: &mut Owner) -> Result<(), String> {
        let delivery = match self.incoming.try_recv() {
            Ok(delivery) => {
                self.output_credit.fetch_add(1, Ordering::Release);
                delivery
            }
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => return Ok(()),
        };
        owner.retain_current_chat_face(
            &self.play,
            &self.basis,
            Some(self.receipts.clone()),
            &delivery.bytes,
        )
    }
}

fn checked_chat_fragment(face: Face, basis: FaceContributionBasis) -> Result<FaceFragment, String> {
    let [action] = face.actions.as_slice() else {
        return Err("resident Chat Face must offer the one selected action".into());
    };
    if action.identity != conduit_chat::CHAT_SEND_ACTION
        || action.intent != conduit_chat::CHAT_SEND_ACTION
        || action.target != conduit_chat::CHAT_MESSAGE_TARGET
        || face.basis.body_id.is_some()
        || face.basis.wake_id.is_some()
        || face.basis.plan_id.is_some()
        || face.basis.active_play_id.is_some()
    {
        return Err("resident Chat Face offered a foreign action or outer Body basis".into());
    }
    let fragment = FaceFragment {
        basis,
        subjects: face.subjects,
        relationships: face.relationships,
        composition: face.composition,
        properties: face.properties,
        text: face.text,
        actions: face.actions,
        disclosures: face.disclosures,
        temporal_references: face.temporal_references,
        temporal_facts: face.temporal_facts,
    };
    fragment
        .validate_bounds()
        .map_err(|error| format!("resident Chat contribution refused: {error:?}"))?;
    Ok(fragment)
}

impl Owner {
    pub(in super::super) fn retain_current_chat_face(
        &mut self,
        play: &BodyPlayIdentity,
        basis: &FaceContributionBasis,
        receipts: Option<PreparedChatReceipts>,
        bytes: &[u8],
    ) -> Result<(), String> {
        if !self.chat_play_is_current(play) {
            return Err("delivered Chat Face differs from the current Body Play".into());
        }
        let face: Face = serde_json::from_slice(bytes)
            .map_err(|error| format!("decode resident Chat Face: {error}"))?;
        face.validate()
            .map_err(|error| format!("validate resident Chat Face: {error:?}"))?;
        if self
            .runtime_chat
            .as_ref()
            .is_some_and(|previous| &previous.play != play || previous.revision >= face.revision)
        {
            return Err("resident Chat Face revision did not advance".into());
        }
        let revision = face.revision;
        let mut fragment = checked_chat_fragment(face, basis.clone())?;
        if receipts.is_none() {
            fragment.actions[0].availability = conduit_face::FaceActionAvailability::Unavailable {
                reason_code: "chat-interaction-route-unavailable".into(),
                explanation: "This Chat contribution has no current interaction route.".into(),
            };
        }
        self.advance_runtime_face_revision()?;
        self.runtime_chat = Some(RetainedChat {
            play: play.clone(),
            fragment,
            receipts,
            revision,
        });
        Ok(())
    }

    pub(in super::super) fn retire_cohort_interaction_faces(
        &mut self,
        play: &BodyPlayIdentity,
    ) -> Result<(), String> {
        if self
            .runtime_chat
            .as_ref()
            .is_some_and(|chat| &chat.play == play)
        {
            self.advance_runtime_face_revision()?;
            self.runtime_chat = None;
        }
        if self
            .runtime_patchbay
            .as_ref()
            .is_some_and(|patchbay| patchbay.matches_play(&play.active_play_id))
        {
            self.runtime_patchbay = None;
        }
        Ok(())
    }

    fn chat_play_is_current(&self, play: &BodyPlayIdentity) -> bool {
        !self.workset_recovery_required
            && !self.execution_persistence_pending
            && self.session.realization().is_some_and(|current| {
                current.play.as_ref() == Some(play) && play.validate_for_borrowed(&current.plan)
            })
    }

    pub(in super::super) fn current_chat_fragment(&self) -> Option<&FaceFragment> {
        self.runtime_chat
            .as_ref()
            .filter(|chat| self.chat_play_is_current(&chat.play))
            .map(|chat| &chat.fragment)
    }

    pub(crate) fn has_current_chat_action(&self, face: &Face) -> bool {
        self.current_chat_fragment().is_some()
            && face.actions.iter().any(|action| {
                action.identity == conduit_chat::CHAT_SEND_ACTION
                    && action.availability.is_available()
            })
    }

    pub(crate) fn submit_resident_chat(
        &self,
        face: &Face,
        show: &MaskShow,
        interaction: &FaceInteraction,
    ) -> Result<BodyLiveForeAdmission, String> {
        let chat = self
            .runtime_chat
            .as_ref()
            .filter(|chat| self.chat_play_is_current(&chat.play))
            .ok_or("resident Chat is unavailable")?;
        if *face != self.local_face_snapshot()?
            || interaction.action_id != conduit_chat::CHAT_SEND_ACTION
            || interaction.target != conduit_chat::CHAT_MESSAGE_TARGET
        {
            return Err("resident Chat interaction differs from the current owner Face".into());
        }
        chat.receipts
            .as_ref()
            .ok_or("resident Chat interaction route is unavailable")?
            .submit(face, show, interaction.clone())
    }
}

impl ChatWorker {
    pub(super) fn run<F>(
        mut self,
        host: &mut StdHost,
        request: conduit_std_host::body_execution::BodyRunRequest<'_>,
        patchbay: Option<patchbay_receiver::PreparedPatchbay>,
        alarm: Option<alarm_output::AlarmOutput>,
        output: &mut super::BoundedOutput,
        timer: &mut super::DeadlineTimer,
        faces: &mut super::runtime_face::RuntimeFaceSender,
        mut started: F,
    ) -> Result<super::RunReport, String>
    where
        F: FnMut(&BodyPlayIdentity, &Wake) -> Result<Option<super::CommittedBodyStartup>, String>,
    {
        use conduit_std_host::body_execution::BodyStartedAcknowledgment;
        let chat = self.queue.clone();
        self.patchbay = patchbay.as_ref().map(|route| route.receiver.clone());
        self.alarm = alarm;
        let queues = [&chat, patchbay.as_ref().map_or(&chat, |route| &route.queue)];
        let count = 1 + usize::from(patchbay.is_some());
        host.run_selected_image_body_plan_with_resident_interactions_to(
            request,
            &queues[..count],
            &mut self,
            output,
            timer,
            faces,
            |play, wake| {
                Ok(started(play, wake)?.map_or(
                    BodyStartedAcknowledgment::LifecycleOnly,
                    BodyStartedAcknowledgment::CommittedStartup,
                ))
            },
        )
        .map(super::RunReport::Image)
    }
}

#[cfg(test)]
#[test]
fn resident_chat_contribution_preserves_the_action_and_reply_lineage() {
    use conduit_chat::{
        ChatConnectionState, ChatFaceConfiguration, ChatFaceState, CommittedChatReplySegment,
    };

    let mut state = ChatFaceState::new(ChatFaceConfiguration {
        title: "Chat".into(),
        history_label: "Conversation".into(),
        input_label: "Message".into(),
        submit_label: "Send".into(),
        status_label: "Connection".into(),
        maximum_message_bytes: 256,
        maximum_history_items: 4,
    })
    .unwrap();
    state
        .set_connection(ChatConnectionState::Connected)
        .unwrap();
    state
        .receive_reply_segment(CommittedChatReplySegment {
            stream: "fixture/reply",
            sequence: 0,
            text: "It is four o’clock.",
        })
        .unwrap();
    let basis = FaceContributionBasis {
        checked_plot_id: "checked/chat".into(),
        plan_id: "plan/clock-chat".into(),
        active_play_id: "play/clock-chat".into(),
        required_interaction_context: None,
    };
    let mut face = state.face().unwrap();
    let fragment = checked_chat_fragment(face.clone(), basis.clone()).unwrap();
    assert_eq!(fragment.basis, basis);
    assert_eq!(fragment.actions, face.actions);
    assert_eq!(fragment.text, face.text);
    assert_eq!(fragment.properties, face.properties);
    face.actions[0].intent = "unexpected/action".into();
    assert!(checked_chat_fragment(face, basis).is_err());
}
