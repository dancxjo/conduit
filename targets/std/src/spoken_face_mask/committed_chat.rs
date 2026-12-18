//! Turn attended, committed speech into the ordinary chat action on this Show.

use super::{SpokenFaceRefusal, SpokenFaceSession};
use conduit_chat::{CHAT_MESSAGE_INPUT, CHAT_MESSAGE_TARGET, CHAT_SEND_ACTION};
use conduit_face::{
    Face, FaceInteraction, FaceInteractionArgument, FaceInteractionLedger, MaskShow,
    UTF8_TEXT_VALUE_KIND,
};

use sha2::{Digest, Sha256};

/// One instance belongs to the owner of one finite Wake admission.
pub struct SpokenChatTurns<'queue> {
    queue: &'queue crate::BodyLiveForeQueue,
    admitted: Vec<[u8; 32]>,
    maximum_turns: usize,
}

impl<'queue> SpokenChatTurns<'queue> {
    pub fn new(
        queue: &'queue crate::BodyLiveForeQueue,
        maximum_turns: usize,
    ) -> Result<Self, String> {
        let port = queue.port();
        if port.front_port_id.as_str() != "chat-interaction"
            || port.value_kind.as_str() != conduit_face::FACE_INTERACTION_VALUE_KIND
        {
            return Err("spoken turn requires the selected resident Chat interaction Fore".into());
        }
        if !(1..=conduit_face::MAX_INTERACTION_LEDGER_ADMISSIONS).contains(&maximum_turns)
            || maximum_turns > usize::from(queue.maximum_items())
        {
            return Err("invalid spoken Chat turn capacity".into());
        }
        Ok(Self {
            queue,
            admitted: Vec::with_capacity(maximum_turns),
            maximum_turns,
        })
    }
}

impl SpokenFaceSession {
    /// Route an attended speech commit through the selected resident Chat input.
    /// The owner supplies the queue and the current Face and Show for this
    /// encounter. Full queues return pressure without accepting the turn.
    pub fn enqueue_committed_chat(
        &self,
        ledger: &mut FaceInteractionLedger,
        turns: &mut SpokenChatTurns<'_>,
        current_face: &Face,
        current_show: &MaskShow,
        encoded_message: &[u8],
        sequence: u64,
    ) -> Result<crate::BodyLiveForeAdmission, String> {
        self.check_current(current_face, current_show)
            .map_err(|refusal| format!("spoken Chat interaction refused: {refusal:?}"))?;
        let message = conduit_tongues::decode_committed_user_message(encoded_message)
            .map_err(|_| String::from("invalid committed speech message"))?;
        let identity: [u8; 32] = Sha256::digest(message.turn_identity.as_bytes()).into();
        if turns.admitted.contains(&identity) {
            return Err("spoken Chat turn already admitted".into());
        }
        if turns.admitted.len() == turns.maximum_turns {
            return Err("spoken Chat turn capacity exhausted".into());
        }
        let interaction = self
            .project_chat_text(message.text, sequence)
            .map_err(|refusal| format!("spoken Chat interaction refused: {refusal:?}"))?;
        match ledger.check_admit(&interaction) {
            Ok(()) => {}
            Err(conduit_face::FaceInteractionRefusal::QueuePressure) => {
                return Ok(crate::BodyLiveForeAdmission::Full);
            }
            Err(refusal) => return Err(format!("spoken Chat admission refused: {refusal:?}")),
        }
        let admission = turns.queue.submit(&interaction.encode())?;
        if matches!(admission, crate::BodyLiveForeAdmission::Accepted { .. }) {
            ledger
                .admit(interaction)
                .expect("exclusive ledger ownership preserves admission preflight");
            turns.admitted.push(identity);
        }
        Ok(admission)
    }

    /// Project one committed user message after the caller has admitted it as
    /// a conversation turn. The selected Face and Show must still be current.
    /// The owner remains responsible for bounded delivery of the interaction.
    pub fn submit_committed_chat(
        &self,
        current_face: &Face,
        current_show: &MaskShow,
        encoded_message: &[u8],
        sequence: u64,
    ) -> Result<FaceInteraction, SpokenFaceRefusal> {
        self.check_current(current_face, current_show)?;
        let message = conduit_tongues::decode_committed_user_message(encoded_message)
            .map_err(|_| SpokenFaceRefusal::InvalidValue)?;
        self.project_chat_text(message.text, sequence)
    }

    fn project_chat_text(
        &self,
        text: String,
        sequence: u64,
    ) -> Result<FaceInteraction, SpokenFaceRefusal> {
        if !self.face.actions.iter().any(|action| {
            action.identity == CHAT_SEND_ACTION
                && action.intent == CHAT_SEND_ACTION
                && action.target == CHAT_MESSAGE_TARGET
        }) {
            return Err(SpokenFaceRefusal::UnknownAction);
        }
        FaceInteraction::new(
            &self.face,
            &self.show,
            CHAT_SEND_ACTION,
            CHAT_MESSAGE_TARGET,
            vec![FaceInteractionArgument {
                name: CHAT_MESSAGE_INPUT.into(),
                value_kind: UTF8_TEXT_VALUE_KIND.into(),
                value: text.into_bytes(),
            }],
            sequence,
        )
        .map_err(SpokenFaceRefusal::Interaction)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spoken_face_mask::available_mask_show;
    use conduit_chat::{ChatConnectionState, ChatFaceConfiguration, ChatFaceState};

    #[test]
    fn committed_chat_projects_exact_text_on_the_current_face_and_show() {
        let mut chat = ChatFaceState::new(ChatFaceConfiguration {
            title: "Chat".into(),
            history_label: "History".into(),
            input_label: "Message".into(),
            submit_label: "Send".into(),
            status_label: "Connection".into(),
            maximum_history_items: 16,
            maximum_message_bytes: 256,
        })
        .unwrap();
        chat.set_connection(ChatConnectionState::Connected).unwrap();
        let face = chat.face().unwrap();
        let show = available_mask_show(&face);
        let session = SpokenFaceSession::new(face.clone(), show.clone()).unwrap();

        let phrase = "What did I say about the crate?";
        let mut committed = conduit_tongues::committed_user_message(
            &conduit_tongues::RecognitionEvent::CommittedSegment {
                role: conduit_tongues::TextRole::Recognition,
                segment_id: conduit_tongues::SegmentId("committed-chat-fixture".into()),
                text: phrase.into(),
                words: Vec::new(),
                language: None,
                speaker_id: None,
                confidence: None,
            },
        )
        .unwrap()
        .unwrap();
        let encoded = conduit_tongues::encode_committed_user_message(&committed).unwrap();
        let interaction = session
            .submit_committed_chat(&face, &show, &encoded, 4)
            .unwrap();
        assert_eq!(interaction.action_id, CHAT_SEND_ACTION);
        assert_eq!(interaction.arguments[0].value.as_slice(), phrase.as_bytes());
        assert_eq!(interaction.sequence, 4);
        FaceInteraction::decode(&interaction.encode())
            .unwrap()
            .validate_against(&face, &show)
            .unwrap();

        committed.source = "partial-recognition".into();
        assert!(matches!(
            session.submit_committed_chat(
                &face,
                &show,
                &serde_json::to_vec(&committed).unwrap(),
                5
            ),
            Err(SpokenFaceRefusal::InvalidValue)
        ));
        chat.set_connection(ChatConnectionState::Disconnected)
            .unwrap();
        let changed_face = chat.face().unwrap();
        assert!(matches!(
            session.submit_committed_chat(&changed_face, &show, &encoded, 5),
            Err(SpokenFaceRefusal::StaleFace)
        ));
    }
}
