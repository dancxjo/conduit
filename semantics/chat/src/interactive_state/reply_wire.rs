//! Bounded decode of the committed speech envelope received by the Chat Face.
use super::*;
use crate::FixedEvidenceText;
use serde::{Deserialize, Serialize};

pub const CHAT_REPLY_EVENT_VALUE_KIND: &str = "speech/committed-reply-event@1";
pub const MAXIMUM_CHAT_REPLY_EVENT_BYTES: u32 = 2_065;
pub const MAXIMUM_CHAT_REPLY_ENVELOPE_BYTES: u32 = 2_048;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
enum CommitReason {
    TonguesBoundary,
    FinalFlush,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Segment {
    stream_identity: FixedEvidenceText<MAXIMUM_CHAT_REPLY_STREAM_BYTES>,
    sequence: u32,
    text: FixedEvidenceText<MAXIMUM_CHAT_REPLY_SEGMENT_BYTES>,
    reason: CommitReason,
}

#[derive(Serialize)]
struct CanonicalSegment<'a> {
    reason: CommitReason,
    sequence: u32,
    stream_identity: &'a str,
    text: &'a str,
}

impl ChatFaceState {
    /// Record the exact canonical segment carried by an admitted reply Cord.
    pub fn receive_reply_envelope(&mut self, input: &[u8]) -> Result<(), ChatStateRefusal> {
        self.receive_reply_envelope_with_boundary(input, None)
    }

    pub fn receive_ordered_reply_envelope(
        &mut self,
        input: &[u8],
        starts_reply: bool,
    ) -> Result<(), ChatStateRefusal> {
        self.receive_reply_envelope_with_boundary(input, Some(starts_reply))
    }

    fn receive_reply_envelope_with_boundary(
        &mut self,
        input: &[u8],
        starts_reply: Option<bool>,
    ) -> Result<(), ChatStateRefusal> {
        let malformed = ChatStateRefusal::MalformedMessage;
        if input.len() > MAXIMUM_CHAT_REPLY_ENVELOPE_BYTES as usize {
            return Err(ChatStateRefusal::OversizeMessage);
        }
        let mut scratch = [0; MAXIMUM_CHAT_REPLY_SEGMENT_BYTES];
        let (segment, consumed) =
            serde_json_core::from_slice_escaped::<Segment>(input, &mut scratch)
                .map_err(|_| malformed)?;
        let canonical = CanonicalSegment {
            stream_identity: segment.stream_identity.as_str(),
            sequence: segment.sequence,
            text: segment.text.as_str(),
            reason: segment.reason,
        };
        let mut encoded = [0; MAXIMUM_CHAT_REPLY_ENVELOPE_BYTES as usize];
        let len = serde_json_core::to_slice(&canonical, &mut encoded).map_err(|_| malformed)?;
        let encoded = &mut encoded[..len];
        // The fixed-buffer encoder uses upper-case hex for Unicode escapes.
        // The speech envelope's serde_json encoding uses lower-case hex.
        let mut offset = 0;
        while offset < encoded.len() {
            if encoded[offset] != b'\\' {
                offset += 1;
            } else if encoded.get(offset + 1) == Some(&b'u') {
                encoded[offset + 2..offset + 6].make_ascii_lowercase();
                offset += 6;
            } else {
                offset += 2;
            }
        }
        if consumed != input.len() || input != encoded {
            return Err(malformed);
        }
        match starts_reply {
            Some(true) if canonical.sequence != 0 => return Err(malformed),
            Some(false)
                if !self.latest_reply_position().is_some_and(|reply| {
                    reply.stream() == canonical.stream_identity && !reply.complete
                }) =>
            {
                return Err(malformed)
            }
            _ => {}
        }
        self.receive_reply_segment(CommittedChatReplySegment {
            stream: canonical.stream_identity,
            sequence: canonical.sequence,
            text: canonical.text,
        })
    }
}
