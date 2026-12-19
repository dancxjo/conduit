//! The stable position of an already committed reply segment in the Chat Face.
use super::*;

pub const CHAT_REPLY_STREAM: &str = "chat/reply-stream";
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
    stream_len: usize,
    stream: [u8; MAXIMUM_CHAT_REPLY_STREAM_BYTES],
}

impl ReplyPosition {
    fn new(stream: &str, sequence: u32) -> Self {
        let mut bytes = [0; MAXIMUM_CHAT_REPLY_STREAM_BYTES];
        bytes[..stream.len()].copy_from_slice(stream.as_bytes());
        Self {
            sequence,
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
            Some(reply) => reply.sequence.checked_add(1),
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
}
