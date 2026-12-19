//! Turn attended, committed speech into the ordinary chat action on this Show.

use super::{ReaderResult, SpokenFaceRefusal, SpokenFaceSession};
use conduit_chat::{CHAT_MESSAGE_INPUT, CHAT_MESSAGE_TARGET, CHAT_SEND_ACTION};
use conduit_face::{
    Face, FaceInteraction, FaceInteractionArgument, MaskShow, UTF8_TEXT_VALUE_KIND,
};

/// One outcome for a committed message admitted by the selected speech input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommittedSpokenTurn {
    Reading(ReaderResult),
    Chat(FaceInteraction),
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
        self.submit_chat_message(message, sequence)
            .map(CommittedSpokenTurn::Chat)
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
        assert_eq!(
            session
                .route_committed_turn(&face, &show, &encoded, None, 4)
                .unwrap(),
            CommittedSpokenTurn::Chat(interaction.clone()),
        );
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

    #[test]
    fn addressed_clock_readings_use_the_latest_face_without_a_chat_action() {
        use conduit_face::{FaceBasis, FaceProperty, FacePropertyValue, FaceRole, FaceSubject};

        let clock_face = |revision, time: &str| {
            Face::new(
                revision,
                FaceBasis {
                    body_id: None,
                    wake_id: None,
                    source_document_id: None,
                    checked_plot_id: None,
                    expanded_plot_id: None,
                    plan_id: None,
                    active_play_id: None,
                    sign_ids: vec![],
                },
                vec![FaceSubject {
                    identity: "subject/civil-clock".into(),
                    name: "Clock".into(),
                    role: FaceRole::Semantic("time/civil-observation".into()),
                }],
                vec![],
                vec![FaceProperty {
                    subject: "subject/civil-clock".into(),
                    name: "local-time".into(),
                    value: FacePropertyValue::Text(time.into()),
                }],
                vec![],
            )
            .unwrap()
        };
        let message = conduit_tongues::committed_user_message(
            &conduit_tongues::RecognitionEvent::CommittedSegment {
                role: conduit_tongues::TextRole::Recognition,
                segment_id: conduit_tongues::SegmentId("clock-question".into()),
                text: "Pete, what time is it?".into(),
                words: Vec::new(),
                language: None,
                speaker_id: None,
                confidence: None,
            },
        )
        .unwrap()
        .unwrap();
        let encoded = conduit_tongues::encode_committed_user_message(&message).unwrap();
        let addresses = conduit_text::AddressSet::new(&["Pete"]).unwrap();

        for (revision, time, spoken) in [
            (1, "11:59:59", "It is 11:59 AM."),
            (2, "12:00:00", "It is 12:00 PM."),
        ] {
            let face = clock_face(revision, time);
            assert!(face.actions.is_empty());
            let show = available_mask_show(&face);
            let mut reader = SpokenFaceSession::new(face.clone(), show.clone()).unwrap();
            assert!(matches!(
                reader.route_committed_turn(&face, &show, &encoded, Some(&addresses), revision),
                Ok(CommittedSpokenTurn::Reading(reading)) if reading.reading
            ));
            assert_eq!(reader.next_segment().unwrap().unwrap().segment.text, spoken);
        }
    }
}
