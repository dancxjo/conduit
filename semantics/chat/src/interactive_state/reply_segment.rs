//! The stable position of an already committed reply segment in the Chat Face.
use super::*;

pub const CHAT_REPLY_STREAM: &str = "chat/reply-stream";
pub const CHAT_REPLY_COMPLETE: &str = "chat/reply-complete";
pub const CHAT_REPLY_SEQUENCE: &str = "chat/reply-sequence";
pub const MAXIMUM_CHAT_REPLY_STREAM_BYTES: usize = 256;
pub const MAXIMUM_CHAT_REPLY_SEGMENT_BYTES: usize = conduit_face::MAX_FACE_TEXT_BYTES;

#[derive(Clone, Copy)]
pub struct CommittedChatReplySegment<'a> {
    pub stream: &'a str,
    pub sequence: u32,
    pub text: &'a str,
}

#[derive(Debug, Clone)]
pub(super) struct ReplyPosition {
    pub(super) sequence: u32,
    pub(super) complete: bool,
    stream_len: usize,
    stream: [u8; MAXIMUM_CHAT_REPLY_STREAM_BYTES],
}

impl ReplyPosition {
    pub(super) fn new(stream: &str, sequence: u32) -> Self {
        let mut bytes = [0; MAXIMUM_CHAT_REPLY_STREAM_BYTES];
        bytes[..stream.len()].copy_from_slice(stream.as_bytes());
        Self {
            sequence,
            complete: false,
            stream_len: stream.len(),
            stream: bytes,
        }
    }

    pub(super) fn stream(&self) -> &str {
        core::str::from_utf8(&self.stream[..self.stream_len]).expect("verified reply identity")
    }
}

impl ChatFaceState {
    /// Expose already committed Body text without waiting for the rest of its reply.
    /// The admitted producer owns the stream identity and segment order.
    pub fn receive_reply_segment(
        &mut self,
        segment: CommittedChatReplySegment<'_>,
    ) -> Result<(), ChatStateRefusal> {
        if segment.stream.is_empty() || segment.stream.len() > MAXIMUM_CHAT_REPLY_STREAM_BYTES {
            return Err(ChatStateRefusal::MalformedMessage);
        }
        if segment.text.is_empty() {
            return Err(ChatStateRefusal::EmptyMessage);
        }
        if segment.text.len() > MAXIMUM_CHAT_REPLY_SEGMENT_BYTES {
            return Err(ChatStateRefusal::OversizeMessage);
        }
        let previous = self
            .ordered_messages()
            .filter_map(|row| row.reply.as_ref())
            .filter(|reply| reply.stream() == segment.stream)
            .last();
        let expected = match previous {
            Some(reply) if !reply.complete => reply.sequence.checked_add(1),
            Some(_) => None,
            None => Some(0),
        };
        // The producer may have older evidence than this finite Face history.
        // Refuse a gap while this stream is retained, or a noninitial unseen stream.
        if expected != Some(segment.sequence) {
            return Err(ChatStateRefusal::MalformedMessage);
        }
        self.record_message(
            segment.text,
            Some(BodyChatRole::Body),
            Some(ReplyPosition::new(segment.stream, segment.sequence)),
        )
    }

    pub(super) fn latest_reply_position(&self) -> Option<&ReplyPosition> {
        self.ordered_messages()
            .filter_map(|row| row.reply.as_ref())
            .last()
    }

    /// Close the last row admitted by the selected ordered reply producer.
    pub fn complete_current_reply(&mut self) -> Result<(), ChatStateRefusal> {
        let reply = self
            .latest_reply_position()
            .cloned()
            .ok_or(ChatStateRefusal::MalformedMessage)?;
        self.complete_reply(reply.stream(), reply.sequence)
    }

    /// Close the exact retained stream at its last committed text segment.
    pub fn complete_reply(
        &mut self,
        stream: &str,
        last_sequence: u32,
    ) -> Result<(), ChatStateRefusal> {
        let refusal = ChatStateRefusal::MalformedMessage;
        let index = self
            .ordered_messages()
            .enumerate()
            .filter_map(|(index, row)| Some((index, row.reply.as_ref()?)))
            .filter(|(_, reply)| reply.stream() == stream)
            .last()
            .filter(|(_, reply)| reply.sequence == last_sequence && !reply.complete)
            .map(|(index, _)| index)
            .ok_or(refusal)?;
        self.bump_revision()?;
        let slot = (self.oldest_message + index) % self.messages.len();
        self.messages[slot]
            .reply
            .as_mut()
            .expect("validated reply row")
            .complete = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completion_marks_the_exact_reply_row_in_both_projections() {
        let configuration = ChatFaceConfiguration {
            title: "Chat".into(),
            history_label: "History".into(),
            input_label: "Message".into(),
            submit_label: "Send".into(),
            status_label: "Connection".into(),
            maximum_history_items: 2,
            maximum_message_bytes: 256,
        };
        let mut prepared = PreparedChatFace::new(configuration.clone()).unwrap();
        let mut chat = ChatFaceState::new(configuration).unwrap();
        chat.receive_reply_segment(CommittedChatReplySegment {
            stream: "reply/first",
            sequence: 0,
            text: "First answer.",
        })
        .unwrap();
        assert!(chat.complete_reply("reply/first", 1).is_err());
        let open_revision = chat.revision();
        chat.complete_reply("reply/first", 0).unwrap();
        assert_eq!(chat.revision(), open_revision + 1);
        assert!(chat.complete_reply("reply/first", 0).is_err());
        assert!(chat
            .receive_reply_segment(CommittedChatReplySegment {
                stream: "reply/first",
                sequence: 1,
                text: "Late text.",
            })
            .is_err());
        let face = chat.face().unwrap();
        assert_eq!(prepared.project(&chat).unwrap(), &face);
        assert!(face.properties.iter().any(|property| {
            property.name == CHAT_REPLY_COMPLETE
                && property.value == FacePropertyValue::Count(1)
                && face
                    .text
                    .iter()
                    .any(|text| text.subject == property.subject && text.text == "First answer.")
        }));
    }
}
