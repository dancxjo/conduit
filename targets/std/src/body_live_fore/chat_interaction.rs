//! Admit one current Chat action from any acknowledged Mask of the committed Face.
use super::{BodyLiveForeAdmission, BodyLiveForeQueue, QueuePlayBinding};
use crate::body_execution::CommittedFaceContribution;
use conduit_chat::{CHAT_MESSAGE_INPUT, CHAT_MESSAGE_TARGET, CHAT_SEND_ACTION};
use conduit_face::{
    Face, FaceInteraction, FacePropertyValue, FaceRelationshipKind, MaskShow, FACE_VALUE_KIND,
    UTF8_TEXT_VALUE_KIND,
};
use conduit_tongues::{
    encode_committed_user_message_into, CommittedUserMessage, CHAT_MESSAGE_VALUE_KIND,
    MAXIMUM_COMMITTED_USER_MESSAGE_BYTES,
};

impl BodyLiveForeQueue {
    /// Reserve one staging slot for the authored resident Chat input.
    pub fn for_resident_chat_plan(
        plan: &conduit_core::Plan,
        control: crate::RunControl,
    ) -> Result<Self, String> {
        if !conduit_core::verify_plan(plan) || !plan.activations.is_empty() {
            return Err("resident Chat input requires a sealed ordinary Plan".into());
        }
        let [fragment] = plan.fragments.as_slice() else {
            return Err("resident Chat input requires one local fragment".into());
        };
        let mut queue = Self::for_local_unseeded_flow_fragment(
            fragment,
            "human",
            control,
            1,
            conduit_ai::MAXIMUM_GENERATED_TURNS,
        )?;
        queue.resident_chat = true;
        if !queue.matches_resident_chat_plan(plan) {
            return Err(
                "resident Chat input differs from the selected publisher and prompt".into(),
            );
        }
        Ok(queue)
    }

    pub(crate) fn is_resident_chat_input(&self) -> bool {
        self.resident_chat
            && self.port().value_kind.as_str() == CHAT_MESSAGE_VALUE_KIND
            && self.initial().is_none()
            && self.maximum_items() == conduit_ai::MAXIMUM_GENERATED_TURNS
            && self.fragment_id.is_some()
    }

    pub(crate) fn matches_resident_chat_plan(&self, plan: &conduit_core::Plan) -> bool {
        let [fragment] = plan.fragments.as_slice() else {
            return false;
        };
        self.is_resident_chat_input()
            && self.plan_id == plan.plan_id
            && self.fragment_id.as_ref() == Some(&fragment.fragment_id)
            && fragment.fore_ports.contains(self.port())
            && fragment.placements.iter().any(|placement| {
                placement.placement_id == self.port().placement_id
                    && placement.kind_id.as_str() == conduit_chat::BODY_CHAT_TURN_PROMPT_KIND
                    && self.port().gear_port_id.as_str() == "message"
            })
            && fragment.placements.iter().any(|placement| {
                placement.kind_id.as_str() == conduit_chat::RESIDENT_CHAT_FACE_PUBLICATION_KIND
                    && placement.implementation_id.as_str()
                        == conduit_std_offers::RESIDENT_CHAT_FACE_IMPLEMENTATION
            })
    }

    /// Stage a typed Chat action in the same Play that published its Face.
    /// Preserve the interaction identity as the source of the committed turn.
    pub fn submit_chat_action(
        &self,
        committed: &crate::CommittedForeValue<'_>,
        show: &MaskShow,
        interaction: &FaceInteraction,
    ) -> Result<BodyLiveForeAdmission, String> {
        let text = self.checked_chat_text(committed, show, interaction)?;
        self.submit_typed_chat_message(None, interaction, text)
            .map(|(admission, _)| admission)
    }

    /// Is this selected resident Chat input attached to the Play that
    /// published the contribution, with an open bounded staging queue?
    pub fn admits_resident_chat(&self, committed: &CommittedFaceContribution) -> bool {
        let state = self.state.lock().expect("live Fore queue lock poisoned");
        self.admits_chat_locked(&state, committed)
    }

    pub(super) fn admits_chat_locked(
        &self,
        state: &super::QueueState,
        committed: &CommittedFaceContribution,
    ) -> bool {
        let scope = committed.scope();
        if committed.current_fragment_for(scope.body_play()).is_err()
            || !committed.fragment().actions.iter().any(|action| {
                action.identity == CHAT_SEND_ACTION
                    && action.availability == conduit_face::FaceActionAvailability::Available
            })
            || self.control.stop_requested()
            || !self.is_resident_chat_input()
            || self.plan_id != *scope.partition_plan()
            || self.fragment_id.as_ref() != Some(scope.fragment())
        {
            return false;
        }
        matches!(
            state.play.as_ref(),
            Some(QueuePlayBinding::Body { identity: active, accepted_chat })
                if *accepted_chat != Some(committed.request()) && active.as_slice() == scope.body_play().active_play_id.as_str().as_bytes()
        ) && !state.close_requested
            && !state.kernel_closed
            && !state.play_terminal
            && state.submitted < self.maximum_items
    }

    /// The installed owner supplies its current composed Face and Show.
    /// The opaque publication can authorize only its own exact Chat action.
    pub fn submit_resident_chat_action(
        &self,
        committed: &CommittedFaceContribution,
        current_face: &Face,
        show: &MaskShow,
        interaction: &FaceInteraction,
    ) -> Result<BodyLiveForeAdmission, String> {
        self.submit_resident_chat_action_with_turn(committed, current_face, show, interaction)
            .map(|(admission, _)| admission)
    }

    /// Return the identity encoded in the submitted message. Only Accepted
    /// establishes a turn to follow. Full leaves the action unsubmitted.
    pub fn submit_resident_chat_action_with_turn(
        &self,
        committed: &CommittedFaceContribution,
        current_face: &Face,
        show: &MaskShow,
        interaction: &FaceInteraction,
    ) -> Result<(BodyLiveForeAdmission, String), String> {
        let text = self.checked_resident_chat_text(committed, current_face, show, interaction)?;
        self.submit_typed_chat_message(Some(committed), interaction, text)
    }

    pub(crate) fn submit_resident_recognition(
        &self,
        committed: &CommittedFaceContribution,
        current_face: &Face,
        show: &MaskShow,
        action: &crate::spoken_face_mask::SpokenChatAction,
    ) -> Result<BodyLiveForeAdmission, String> {
        let text =
            self.checked_resident_chat_text(committed, current_face, show, action.interaction())?;
        self.submit_recognized_message(Some(committed), text, action.message())
    }

    fn checked_resident_chat_text<'a>(
        &self,
        committed: &CommittedFaceContribution,
        current_face: &Face,
        show: &MaskShow,
        interaction: &'a FaceInteraction,
    ) -> Result<&'a [u8], String> {
        if !self.admits_resident_chat(committed)
            || !has_resident_chat_source(current_face, committed)
        {
            return Err(
                "resident Chat action has no matching current input and publication".into(),
            );
        }
        checked_chat_text(current_face, show, interaction)
    }

    fn submit_typed_chat_message(
        &self,
        publication: Option<&CommittedFaceContribution>,
        interaction: &FaceInteraction,
        text: &[u8],
    ) -> Result<(BodyLiveForeAdmission, String), String> {
        let message = CommittedUserMessage {
            turn_identity: format!("face-interaction/{}/turn", interaction.identity.as_str()),
            role: "user".into(),
            source: conduit_tongues::FACE_ACTION_CHAT_SOURCE.into(),
            text: std::str::from_utf8(text)
                .map_err(|_| "Chat action text is not UTF-8")?
                .into(),
        };
        let admission = self.submit_chat_message(publication, &message)?;
        Ok((admission, message.turn_identity))
    }

    pub(crate) fn submit_recognized_chat_action(
        &self,
        committed: &crate::CommittedForeValue<'_>,
        show: &MaskShow,
        interaction: &FaceInteraction,
        message: &CommittedUserMessage,
    ) -> Result<BodyLiveForeAdmission, String> {
        let text = self.checked_chat_text(committed, show, interaction)?;
        self.submit_recognized_message(None, text, message)
    }

    fn submit_recognized_message(
        &self,
        publication: Option<&CommittedFaceContribution>,
        text: &[u8],
        message: &CommittedUserMessage,
    ) -> Result<BodyLiveForeAdmission, String> {
        if text
            != conduit_tongues::project_committed_turn_text(message)
                .map_err(|why| format!("recognized Chat message refused: {why:?}"))?
                .as_bytes()
        {
            return Err("recognized Chat message differs from the selected action".into());
        }
        self.submit_chat_message(publication, message)
    }

    fn checked_chat_text<'a>(
        &self,
        committed: &crate::CommittedForeValue<'_>,
        show: &MaskShow,
        interaction: &'a FaceInteraction,
    ) -> Result<&'a [u8], String> {
        if self.port().value_kind.as_str() != CHAT_MESSAGE_VALUE_KIND {
            return Err("selected Fore does not take committed Chat messages".into());
        }
        let scope = committed.scope();
        if scope.fore.value_kind.as_str() != FACE_VALUE_KIND
            || !self.matches_committed_fragment(scope)
        {
            return Err("Chat Face and input Fore belong to different Plays".into());
        }
        let face: Face = serde_json::from_slice(committed.bytes())
            .map_err(|why| format!("committed Chat Face refused: {why}"))?;
        checked_chat_text(&face, show, interaction)
    }

    fn submit_chat_message(
        &self,
        publication: Option<&CommittedFaceContribution>,
        message: &CommittedUserMessage,
    ) -> Result<BodyLiveForeAdmission, String> {
        self.stage_for_publication(publication, |slot| {
            write_chat_slot(slot, message)?;
            self.validate_submission(slot)
        })
    }
}

fn write_chat_slot(slot: &mut Vec<u8>, message: &CommittedUserMessage) -> Result<(), String> {
    slot.resize(slot.capacity().min(MAXIMUM_COMMITTED_USER_MESSAGE_BYTES), 0);
    let length = encode_committed_user_message_into(message, slot)
        .map_err(|why| format!("committed Chat message refused: {why:?}"))?;
    slot.truncate(length);
    Ok(())
}

fn checked_chat_text<'a>(
    face: &Face,
    show: &MaskShow,
    interaction: &'a FaceInteraction,
) -> Result<&'a [u8], String> {
    interaction
        .validate_against(face, show)
        .map_err(|why| format!("current Chat interaction refused: {why:?}"))?;
    let [argument] = interaction.arguments.as_slice() else {
        return Err("Chat action needs one text argument".into());
    };
    if interaction.action_id != CHAT_SEND_ACTION
        || interaction.target != CHAT_MESSAGE_TARGET
        || argument.name != CHAT_MESSAGE_INPUT
        || argument.value_kind != UTF8_TEXT_VALUE_KIND
    {
        return Err("interaction does not select the ordinary Chat submission".into());
    }
    Ok(&argument.value)
}

fn has_resident_chat_source(face: &Face, committed: &CommittedFaceContribution) -> bool {
    let play = committed.scope().body_play();
    if face.basis.body_id.as_ref() != Some(&play.body_id)
        || face.basis.wake_id.as_ref() != Some(&play.wake_id)
    {
        return false;
    }
    let fragment = committed.fragment();
    // A previous Face can carry an identical Send action in the same
    // Play. Bind it to the same reply phase and turn as the current publication.
    let reply_state = |property: &&conduit_face::FaceProperty| {
        matches!(
            property.name.as_str(),
            conduit_chat::CHAT_CLOSED_BODY_REPLY_TURN_PROPERTY
                | conduit_chat::CHAT_PENDING_BODY_REPLY_TURN_PROPERTY
        )
    };
    if !fragment
        .properties
        .iter()
        .filter(reply_state)
        .eq(face.properties.iter().filter(reply_state))
    {
        return false;
    }
    let Some(action) = fragment
        .actions
        .iter()
        .find(|action| action.identity == CHAT_SEND_ACTION)
    else {
        return false;
    };
    if !face.actions.contains(action) {
        return false;
    }
    face.relationships.iter().any(|relation| {
        if relation.kind != FaceRelationshipKind::Describes || relation.target != action.target {
            return false;
        }
        let identifies = |name: &str, expected: &str| {
            face.properties.iter().any(|property| {
                property.subject == relation.source
                    && property.name == name
                    && matches!(&property.value, FacePropertyValue::Identity(value) if value == expected)
            })
        };
        identifies("checked-plot-id", fragment.basis.checked_plot_id.as_str())
            && identifies("plan-id", play.plan_id.as_str())
            && identifies("active-play-id", play.active_play_id.as_str())
            && face.properties.iter().any(|property| {
                property.subject == relation.source
                    && property.name.starts_with("action/")
                    && matches!(&property.value, FacePropertyValue::Identity(value) if value == CHAT_SEND_ACTION)
            })
    })
}

#[cfg(test)]
#[test]
fn resident_slot_reuses_storage_for_exact_recognition_and_typed_turns() {
    let mut slot = Vec::with_capacity(MAXIMUM_COMMITTED_USER_MESSAGE_BYTES);
    for (source, text) in [
        (
            "committed-external-speech",
            "What did I say about \"café\"?",
        ),
        (conduit_tongues::FACE_ACTION_CHAT_SOURCE, "Time?"),
    ] {
        let message = CommittedUserMessage {
            turn_identity: format!("{source}/turn"),
            role: "user".into(),
            source: source.into(),
            text: text.into(),
        };
        let expected = conduit_tongues::encode_committed_user_message(&message).unwrap();
        let probe = crate::allocation_probe::begin();
        write_chat_slot(&mut slot, &message).unwrap();
        assert_eq!(probe.finish(), 0);
        assert_eq!(slot, expected);
        let mut short = Vec::with_capacity(expected.len() - 1);
        assert!(write_chat_slot(&mut short, &message).is_err());
        assert_eq!(short.capacity(), expected.len() - 1);
    }
}
