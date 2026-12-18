//! Turn attended, committed speech into the ordinary chat action on this Show.

use super::{ReaderResult, SpokenFaceRefusal, SpokenFaceSession};
use conduit_chat::{CHAT_MESSAGE_INPUT, CHAT_MESSAGE_TARGET, CHAT_SEND_ACTION, CHAT_SUBMIT_KIND};
use conduit_face::{
    Face, FaceInteraction, FaceInteractionArgument, FaceInteractionLedger, MaskShow,
    UTF8_TEXT_VALUE_KIND,
};
use sha2::{Digest, Sha256};

/// One outcome for a committed message admitted by the selected speech input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommittedSpokenTurn {
    Reading(ReaderResult),
    Chat(CommittedChatTurn),
}

/// Exact Chat interaction and identity of the recognition turn that produced it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommittedChatTurn {
    identity: [u8; 32],
    interaction: FaceInteraction,
}

impl CommittedChatTurn {
    pub fn interaction(&self) -> &FaceInteraction {
        &self.interaction
    }
}

/// Bounded replay custody for the selected Chat Fore of one owner Play.
pub struct SpokenChatAdmission<'queue> {
    queue: &'queue crate::BodyLiveForeQueue,
    admitted: Vec<[u8; 32]>,
    maximum_turns: usize,
}

impl<'queue> SpokenChatAdmission<'queue> {
    pub fn bind(
        queue: &'queue crate::BodyLiveForeQueue,
        plan: &conduit_core::Plan,
        control: &crate::RunControl,
        maximum_turns: usize,
    ) -> Result<Self, String> {
        let port = queue.port();
        if !conduit_core::verify_plan(plan)
            || !queue.matches_plan(plan, control)
            || port.value_kind.as_str() != conduit_face::FACE_INTERACTION_VALUE_KIND
            || !plan.fragments[0].placements.iter().any(|placement| {
                placement.placement_id == port.placement_id
                    && placement.kind_id.as_str() == CHAT_SUBMIT_KIND
            })
        {
            return Err(
                "spoken Chat requires the selected interaction Fore and Play control".into(),
            );
        }
        if !(1..=conduit_face::MAX_INTERACTION_LEDGER_ADMISSIONS).contains(&maximum_turns)
            || maximum_turns > usize::from(queue.maximum_items())
        {
            return Err("spoken Chat turn capacity exceeds its admitted queue".into());
        }
        Ok(Self {
            queue,
            admitted: Vec::with_capacity(maximum_turns),
            maximum_turns,
        })
    }

    /// Full preserves the turn for retry. A successful admission retires the
    /// recognition identity even if a caller later supplies another sequence.
    pub fn submit(
        &mut self,
        ledger: &mut FaceInteractionLedger,
        face: &Face,
        show: &MaskShow,
        turn: CommittedChatTurn,
    ) -> Result<crate::BodyLiveForeAdmission, String> {
        if self.admitted.contains(&turn.identity) {
            return Err("spoken Chat turn already admitted".into());
        }
        if self.admitted.len() == self.maximum_turns {
            return Err("spoken Chat turn capacity exhausted".into());
        }
        let result = self
            .queue
            .submit_face_interaction(ledger, face, show, turn.interaction)?;
        if matches!(result, crate::BodyLiveForeAdmission::Accepted { .. }) {
            self.admitted.push(turn.identity);
        }
        Ok(result)
    }
}

impl SpokenFaceSession {
    /// Route an attended turn against the current Face and acknowledged Show.
    /// The caller retains responsibility for admission, output, and delivery.
    pub fn route_committed_turn(
        &mut self,
        current_face: &Face,
        current_show: &MaskShow,
        encoded_message: &[u8],
        addresses: Option<&conduit_text::AddressSet>,
        sequence: u64,
    ) -> Result<CommittedSpokenTurn, SpokenFaceRefusal> {
        self.check_current(current_face, current_show)?;
        let message = conduit_tongues::decode_committed_user_message(encoded_message)
            .map_err(|_| SpokenFaceRefusal::InvalidValue)?;
        if let Some(reading) = self.read_committed_message(
            current_face,
            current_show,
            &message,
            encoded_message,
            addresses,
            sequence,
        )? {
            return Ok(CommittedSpokenTurn::Reading(reading));
        }
        let identity = Sha256::digest(message.turn_identity.as_bytes()).into();
        self.submit_chat_message(message, sequence)
            .map(|interaction| {
                CommittedSpokenTurn::Chat(CommittedChatTurn {
                    identity,
                    interaction,
                })
            })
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
        self.submit_chat_message(message, sequence)
    }

    fn submit_chat_message(
        &self,
        message: conduit_tongues::CommittedUserMessage,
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
                value: message.text.into_bytes(),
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
        let mut session = SpokenFaceSession::new(face.clone(), show.clone()).unwrap();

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
        let CommittedSpokenTurn::Chat(routed) = session
            .route_committed_turn(&face, &show, &encoded, None, 4)
            .unwrap()
        else {
            panic!("Chat question did not produce an interaction");
        };
        assert_eq!(routed.interaction(), &interaction);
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
