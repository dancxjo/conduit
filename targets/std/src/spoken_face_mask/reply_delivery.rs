//! Deliver committed Body replies through the current Show in publication order.

use super::{ChatReplyPosition, SpokenFaceRefusal, SpokenFaceSession};
use conduit_chat::{committed_chat_replies, BodyChatReplySegment};
use conduit_face::{Face, MaskShow};

/// Passive publication must never retry an interrupted utterance. An explicit
/// request may retry its exact segment while it remains on the current Face.
#[derive(Clone, Copy)]
pub(super) enum ReplyCursor {
    Delivered(ChatReplyPosition),
    Interrupted(ChatReplyPosition),
}

impl SpokenFaceSession {
    /// Read the current Face's committed Body reply before selecting acoustic effects.
    pub fn committed_body_replies(
        &self,
        current_face: &Face,
        current_show: &MaskShow,
    ) -> Result<Vec<BodyChatReplySegment>, SpokenFaceRefusal> {
        self.check_current(current_face, current_show)?;
        committed_chat_replies(&self.face).map_err(|_| SpokenFaceRefusal::InvalidValue)
    }

    /// Begin the next eligible segment, skipping any interrupted turn.
    /// A later segment of the current reply cannot skip an unacknowledged index.
    pub fn begin_next_body_reply(
        &mut self,
        current_face: &Face,
        current_show: &MaskShow,
    ) -> Result<Option<ChatReplyPosition>, SpokenFaceRefusal> {
        let next = self
            .committed_body_replies(current_face, current_show)?
            .into_iter()
            .find(|segment| match self.reply_cursor {
                None => true,
                Some(ReplyCursor::Delivered(previous)) => {
                    (*segment.turn(), *segment.index()) > (previous.turn, previous.index)
                }
                Some(ReplyCursor::Interrupted(previous)) => *segment.turn() > previous.turn,
            });
        next.map(|segment| self.begin_published_reply(segment))
            .transpose()
    }

    /// Begin exact text delivery for one committed segment on the current Show.
    pub fn begin_body_reply(
        &mut self,
        current_face: &Face,
        current_show: &MaskShow,
        reply: ChatReplyPosition,
    ) -> Result<(), SpokenFaceRefusal> {
        self.check_current(current_face, current_show)?;
        self.check_next_body_reply(reply)?;
        let segment = committed_chat_replies(&self.face)
            .map_err(|_| SpokenFaceRefusal::InvalidValue)?
            .into_iter()
            .find(|segment| (*segment.turn(), *segment.index()) == (reply.turn, reply.index))
            .ok_or(SpokenFaceRefusal::UnknownSubject)?;
        self.start_body_reply(reply, segment);
        Ok(())
    }

    fn begin_published_reply(
        &mut self,
        segment: BodyChatReplySegment,
    ) -> Result<ChatReplyPosition, SpokenFaceRefusal> {
        let position = ChatReplyPosition {
            turn: *segment.turn(),
            index: *segment.index(),
        };
        self.check_next_body_reply(position)?;
        self.start_body_reply(position, segment);
        Ok(position)
    }

    fn check_next_body_reply(&self, reply: ChatReplyPosition) -> Result<(), SpokenFaceRefusal> {
        if self.reading.is_some() || self.pending.is_some() || self.pending_batch.is_some() {
            return Err(SpokenFaceRefusal::SpeechPressure);
        }
        let next = match self.reply_cursor {
            Some(ReplyCursor::Delivered(previous)) if previous.turn == reply.turn => {
                previous.index.checked_add(1) == Some(reply.index)
            }
            Some(ReplyCursor::Interrupted(previous)) if previous.turn == reply.turn => {
                reply == previous
            }
            Some(ReplyCursor::Delivered(previous) | ReplyCursor::Interrupted(previous)) => {
                reply.turn > previous.turn && reply.index == 0
            }
            None => reply.index == 0,
        };
        if !next {
            return Err(SpokenFaceRefusal::ChatReplyOutOfOrder);
        }
        Ok(())
    }

    fn start_body_reply(&mut self, position: ChatReplyPosition, segment: BodyChatReplySegment) {
        self.begin_message(segment.text().clone());
        self.chat_reply = Some(position);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spoken_face_mask::available_mask_show;
    use conduit_chat::{ChatFaceConfiguration, ChatFaceState};

    #[test]
    fn spoken_mask_reads_only_committed_body_text_from_the_current_face() {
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
        chat.receive_from(
            conduit_chat::BodyChatRole::Human,
            b"What is your full name?",
        )
        .unwrap();
        let reply = BodyChatReplySegment::new(0, "My name is Pete Oakesworth.".into(), 1).unwrap();
        chat.receive_reply_segment(reply.clone()).unwrap();
        let face = chat.face().unwrap();
        let show = available_mask_show(&face);
        let mut session = SpokenFaceSession::new(face.clone(), show.clone()).unwrap();
        assert_eq!(
            session.committed_body_replies(&face, &show).unwrap(),
            vec![reply]
        );
        let position = ChatReplyPosition { turn: 1, index: 0 };
        session.begin_body_reply(&face, &show, position).unwrap();
        let packet = session.next_segment().unwrap().unwrap();
        assert_eq!(packet.chat_reply, Some(position));
        assert_eq!(packet.segment.text, "My name is Pete Oakesworth.");
        assert_eq!(
            session.begin_body_reply(&face, &show, position),
            Err(SpokenFaceRefusal::SpeechPressure)
        );

        chat.receive_reply_segment(
            BodyChatReplySegment::new(1, "I am listening.".into(), 1).unwrap(),
        )
        .unwrap();
        assert_eq!(
            session.committed_body_replies(&chat.face().unwrap(), &show),
            Err(SpokenFaceRefusal::StaleFace),
        );
    }

    #[test]
    fn stopped_partial_batch_keeps_exact_reply_and_delivered_prefix() {
        use crate::spoken_face_mask::{
            tests::fixture_batch_receipt, ReaderCommand, SpokenBatchDelivery, SpokenTurnOutcome,
        };
        let mut chat = ChatFaceState::new(ChatFaceConfiguration {
            title: "Chat".into(),
            history_label: "History".into(),
            input_label: "Message".into(),
            submit_label: "Send".into(),
            status_label: "Connection".into(),
            maximum_history_items: 4,
            maximum_message_bytes: 256,
        })
        .unwrap();
        chat.receive_reply_segment(
            BodyChatReplySegment::new(
                0,
                "First sentence. Second sentence. Third sentence.".into(),
                1,
            )
            .unwrap(),
        )
        .unwrap();
        let face = chat.face().unwrap();
        let show = available_mask_show(&face);
        let mut reader = SpokenFaceSession::new(face.clone(), show.clone()).unwrap();
        let position = reader.begin_next_body_reply(&face, &show).unwrap().unwrap();
        let batch = reader.next_batch_with_limits(2, 8).unwrap().unwrap();
        batch.validate(&face, &show).unwrap();
        assert_eq!(batch.segments.len(), 2);
        assert!(batch
            .segments
            .iter()
            .all(|packet| packet.chat_reply == Some(position)));
        for changed in [
            None,
            Some(ChatReplyPosition { turn: 2, index: 0 }),
            Some(ChatReplyPosition { turn: 1, index: 1 }),
        ] {
            let mut altered = batch.clone();
            altered.segments[1].chat_reply = changed;
            assert_eq!(
                altered.validate(&face, &show),
                Err(SpokenFaceRefusal::SpeechReceipt)
            );
            altered.segments[0].chat_reply = changed;
            assert_eq!(
                altered.validate(&face, &show),
                Err(SpokenFaceRefusal::SpeechReceipt)
            );
        }
        let receipt = fixture_batch_receipt(&batch);
        let bytes = receipt.pcm_bytes;
        assert!(reader
            .acknowledge_batch(SpokenBatchDelivery::Completed(receipt))
            .unwrap()
            .is_none());
        assert_eq!(
            reader.refresh_silently(face.clone(), show.clone()),
            Err(SpokenFaceRefusal::SpeechPressure)
        );
        let stopped = reader
            .command(&face, &show, ReaderCommand::Stop, 2)
            .unwrap()
            .interrupted
            .unwrap();
        assert_eq!(stopped.chat_reply, Some(position));
        assert_eq!(stopped.outcome, SpokenTurnOutcome::Cancelled);
        assert_eq!(stopped.completed_segments, 2);
        assert_eq!(stopped.produced_pcm_bytes, u64::from(bytes));
        reader.refresh_silently(face.clone(), show.clone()).unwrap();
        assert!(reader
            .begin_next_body_reply(&face, &show)
            .unwrap()
            .is_none());
        assert!(reader.next_batch().unwrap().is_none());
    }

    #[test]
    fn interruption_stops_automatic_replay_but_keeps_the_next_turn_available() {
        use crate::spoken_face_mask::{SpokenDelivery, SpokenTurnOutcome};
        for (delivery, expected) in [
            (SpokenDelivery::Cancelled, SpokenTurnOutcome::Cancelled),
            (
                SpokenDelivery::Failed("underrun".into()),
                SpokenTurnOutcome::Failed("underrun".into()),
            ),
        ] {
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
            chat.receive_reply_segment(BodyChatReplySegment::new(0, "First.".into(), 1).unwrap())
                .unwrap();
            let face = chat.face().unwrap();
            let show = available_mask_show(&face);
            let mut reader = SpokenFaceSession::new(face.clone(), show.clone()).unwrap();
            let first = reader.begin_next_body_reply(&face, &show).unwrap().unwrap();
            reader.next_segment().unwrap().unwrap();
            let receipt = reader.acknowledge(delivery).unwrap().unwrap();
            assert_eq!(receipt.outcome, expected);
            assert_eq!(receipt.chat_reply, Some(first));
            assert_eq!(receipt.completed_segments, 0);
            assert_eq!(reader.begin_next_body_reply(&face, &show).unwrap(), None);
            chat.receive_reply_segment(BodyChatReplySegment::new(1, "Late.".into(), 1).unwrap())
                .unwrap();
            let face = chat.face().unwrap();
            let show = available_mask_show(&face);
            reader.refresh_silently(face.clone(), show.clone()).unwrap();
            assert_eq!(reader.begin_next_body_reply(&face, &show).unwrap(), None);
            assert_eq!(
                reader.begin_body_reply(&face, &show, ChatReplyPosition { turn: 1, index: 1 }),
                Err(SpokenFaceRefusal::ChatReplyOutOfOrder)
            );
            reader.begin_body_reply(&face, &show, first).unwrap();
            assert_eq!(
                reader.next_segment().unwrap().unwrap().segment.text,
                "First."
            );
            reader
                .acknowledge(SpokenDelivery::Cancelled)
                .unwrap()
                .unwrap();
            chat.receive_reply_segment(
                BodyChatReplySegment::new(0, "Follow-up.".into(), 2).unwrap(),
            )
            .unwrap();
            let face = chat.face().unwrap();
            let show = available_mask_show(&face);
            reader.refresh_silently(face.clone(), show.clone()).unwrap();
            assert_eq!(
                reader.begin_next_body_reply(&face, &show).unwrap(),
                Some(ChatReplyPosition { turn: 2, index: 0 })
            );
            assert_eq!(
                reader.next_segment().unwrap().unwrap().segment.text,
                "Follow-up."
            );
        }
    }

    #[test]
    fn acknowledged_body_prefix_is_not_reissued_after_face_refresh() {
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
        let mut session = None;
        for (index, words) in [
            "I am Pete Oakesworth.",
            "I can hear you.",
            "I am still listening.",
        ]
        .into_iter()
        .enumerate()
        {
            chat.receive_reply_segment(
                BodyChatReplySegment::new(index as u16, words.into(), 9).unwrap(),
            )
            .unwrap();
            let face = chat.face().unwrap();
            let show = available_mask_show(&face);
            let reader = session
                .get_or_insert_with(|| SpokenFaceSession::new(face.clone(), show.clone()).unwrap());
            reader.refresh_silently(face.clone(), show.clone()).unwrap();
            if index > 0 {
                assert_eq!(
                    reader.begin_body_reply(
                        &face,
                        &show,
                        ChatReplyPosition {
                            turn: 9,
                            index: index as u16 - 1
                        }
                    ),
                    Err(SpokenFaceRefusal::ChatReplyOutOfOrder),
                );
            }
            let position = ChatReplyPosition {
                turn: 9,
                index: index as u16,
            };
            assert_eq!(
                reader.begin_next_body_reply(&face, &show).unwrap(),
                Some(position)
            );
            let packet = reader.next_segment().unwrap().unwrap();
            assert_eq!(packet.segment.text, words);
            let receipt = reader
                .acknowledge(super::super::SpokenDelivery::Completed(
                    super::super::SpokenAudioReceipt {
                        stream_identity: packet.segment.stream_identity,
                        sequence: packet.segment.sequence,
                        source_show_id: packet.show_id,
                        speech_plan_id: "plan/fixture".into(),
                        speech_play_id: "play/fixture".into(),
                        text_sha256: packet.text_sha256,
                        provider_sha256: "a".repeat(64),
                        pcm_sha256: "b".repeat(64),
                        pcm_bytes: 2,
                    },
                ))
                .unwrap()
                .unwrap();
            assert_eq!(receipt.chat_reply, Some(position));
            assert_eq!(reader.begin_next_body_reply(&face, &show).unwrap(), None);
            assert_eq!(receipt.completed_segments, 1);
        }
    }
}
