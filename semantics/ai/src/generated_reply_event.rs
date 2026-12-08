//! Success boundaries for sequential generated replies on one open Flow.

use alloc::vec::Vec;

use crate::{
    decode_generated_text_chunk, encode_generated_text_chunk, GeneratedTextChunk,
    GeneratedTextFlowRefusal, MAXIMUM_GENERATED_TEXT_CHUNK_VALUE_BYTES,
};

pub const GENERATED_REPLY_EVENT_VALUE_KIND: &str = "llm/generated-reply-event@1";
const MAGIC: &[u8; 8] = b"CDTGRP01";
const HEADER_BYTES: usize = 8 + 8 + 1;
pub const MAXIMUM_GENERATED_REPLY_EVENT_BYTES: usize =
    HEADER_BYTES + MAXIMUM_GENERATED_TEXT_CHUNK_VALUE_BYTES;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GeneratedReplyEvent {
    Delta {
        reply: u64,
        chunk: GeneratedTextChunk,
    },
    Completed {
        reply: u64,
    },
}

impl GeneratedReplyEvent {
    pub fn encode(&self) -> Result<Vec<u8>, GeneratedTextFlowRefusal> {
        let (reply, tag, payload) = match self {
            Self::Delta { reply, chunk } => (*reply, 0, encode_generated_text_chunk(chunk)?),
            Self::Completed { reply } => (*reply, 1, Vec::new()),
        };
        let mut bytes = Vec::with_capacity(HEADER_BYTES + payload.len());
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&reply.to_le_bytes());
        bytes.push(tag);
        bytes.extend_from_slice(&payload);
        Ok(bytes)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, GeneratedTextFlowRefusal> {
        if !(HEADER_BYTES..=MAXIMUM_GENERATED_REPLY_EVENT_BYTES).contains(&bytes.len())
            || bytes.get(..8) != Some(MAGIC)
        {
            return Err(GeneratedTextFlowRefusal::ChunkOverflow);
        }
        let reply = u64::from_le_bytes(bytes[8..16].try_into().expect("checked reply header"));
        let payload = &bytes[HEADER_BYTES..];
        match bytes[16] {
            0 => Ok(Self::Delta {
                reply,
                chunk: decode_generated_text_chunk(payload)?,
            }),
            1 if payload.is_empty() => Ok(Self::Completed { reply }),
            _ => Err(GeneratedTextFlowRefusal::ChunkOverflow),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_completed_reply_has_an_exact_payload_free_boundary() {
        let completion = GeneratedReplyEvent::Completed { reply: 7 };
        let mut encoded = completion.encode().unwrap();
        assert_eq!(encoded.len(), HEADER_BYTES);
        assert_eq!(GeneratedReplyEvent::decode(&encoded), Ok(completion));
        encoded.push(0);
        assert_eq!(
            GeneratedReplyEvent::decode(&encoded),
            Err(GeneratedTextFlowRefusal::ChunkOverflow)
        );
    }

    #[test]
    fn a_delta_keeps_reply_identity_and_canonical_chunk() {
        let event = GeneratedReplyEvent::Delta {
            reply: 8,
            chunk: GeneratedTextChunk::new(0, "COPPER KITE".into()).unwrap(),
        };
        let mut encoded = event.encode().unwrap();
        assert_eq!(GeneratedReplyEvent::decode(&encoded), Ok(event));
        encoded.pop();
        assert_eq!(
            GeneratedReplyEvent::decode(&encoded),
            Err(GeneratedTextFlowRefusal::ChunkOverflow)
        );
    }
}
