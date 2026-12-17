//! Bounded committed speech with explicit per-reply completion.

use crate::{
    decode_speakable_segment, encode_speakable_segment, SpeakableSegment, SpeechCommitRefusal,
    MAXIMUM_ENCODED_SPEAKABLE_SEGMENT_BYTES,
};

pub const COMMITTED_REPLY_SPEECH_VALUE_KIND: &str = "speech/committed-reply-event@1";
const MAGIC: &[u8; 8] = b"CDTSRP01";
const HEADER_BYTES: usize = 17;
pub const MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES: usize =
    HEADER_BYTES + MAXIMUM_ENCODED_SPEAKABLE_SEGMENT_BYTES;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommittedReplySpeech {
    Segment {
        reply: u64,
        segment: SpeakableSegment,
    },
    Completed {
        reply: u64,
    },
}

impl CommittedReplySpeech {
    pub fn encode(&self) -> Result<Vec<u8>, ReplySpeechRefusal> {
        let (reply, tag, payload) = match self {
            Self::Segment { reply, segment } => (
                *reply,
                0,
                encode_speakable_segment(segment).map_err(ReplySpeechRefusal::Commit)?,
            ),
            Self::Completed { reply } => (*reply, 1, Vec::new()),
        };
        let mut bytes = Vec::with_capacity(HEADER_BYTES + payload.len());
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&reply.to_le_bytes());
        bytes.push(tag);
        bytes.extend_from_slice(&payload);
        Ok(bytes)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, ReplySpeechRefusal> {
        if !(HEADER_BYTES..=MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES).contains(&bytes.len())
            || bytes.get(..8) != Some(MAGIC)
        {
            return Err(ReplySpeechRefusal::Encoding);
        }
        let reply = u64::from_le_bytes(bytes[8..16].try_into().expect("checked reply header"));
        let payload = &bytes[HEADER_BYTES..];
        match bytes[16] {
            0 => Ok(Self::Segment {
                reply,
                segment: decode_speakable_segment(payload).map_err(ReplySpeechRefusal::Commit)?,
            }),
            1 if payload.is_empty() => Ok(Self::Completed { reply }),
            _ => Err(ReplySpeechRefusal::Encoding),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ReplySpeechRefusal {
    Encoding,
    Commit(SpeechCommitRefusal),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completion_requires_an_exact_header_and_retains_reply_identity() {
        let event = CommittedReplySpeech::Completed { reply: 12 };
        let mut bytes = event.encode().unwrap();
        assert_eq!(CommittedReplySpeech::decode(&bytes), Ok(event));
        bytes.push(0);
        assert_eq!(
            CommittedReplySpeech::decode(&bytes),
            Err(ReplySpeechRefusal::Encoding)
        );
    }
}
