//! Success boundaries for sequential generated replies on one open Flow.

use alloc::vec::Vec;

use crate::{
    encode_generated_text_chunk, GeneratedTextChunk, GeneratedTextFlowRefusal,
    MAXIMUM_GENERATED_TEXT_CHUNK_VALUE_BYTES,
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
        let (reply, payload) = match self {
            Self::Delta { reply, chunk } => (*reply, Some(encode_generated_text_chunk(chunk)?)),
            Self::Completed { reply } => (*reply, None),
        };
        let length = HEADER_BYTES + payload.as_ref().map_or(0, Vec::len);
        let mut bytes = alloc::vec![0; length];
        encode_generated_reply_event_into(reply, payload.as_deref(), &mut bytes)?;
        Ok(bytes)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, GeneratedTextFlowRefusal> {
        match view_generated_reply_event(bytes)? {
            GeneratedReplyEventView::Delta {
                reply,
                sequence,
                text,
            } => Ok(Self::Delta {
                reply,
                chunk: GeneratedTextChunk::new(sequence, text.into())
                    .map_err(|_| GeneratedTextFlowRefusal::ChunkOverflow)?,
            }),
            GeneratedReplyEventView::Completed { reply } => Ok(Self::Completed { reply }),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GeneratedReplyEventView<'a> {
    Delta {
        reply: u64,
        sequence: u64,
        text: &'a str,
    },
    Completed {
        reply: u64,
    },
}

impl<'a> From<&'a GeneratedReplyEvent> for GeneratedReplyEventView<'a> {
    fn from(event: &'a GeneratedReplyEvent) -> Self {
        match event {
            GeneratedReplyEvent::Delta { reply, chunk } => Self::Delta {
                reply: *reply,
                sequence: *chunk.sequence(),
                text: chunk.text(),
            },
            GeneratedReplyEvent::Completed { reply } => Self::Completed { reply: *reply },
        }
    }
}

/// Borrow the checked reply delta directly from the admitted event bytes.
pub fn view_generated_reply_event(
    bytes: &[u8],
) -> Result<GeneratedReplyEventView<'_>, GeneratedTextFlowRefusal> {
    if !(HEADER_BYTES..=MAXIMUM_GENERATED_REPLY_EVENT_BYTES).contains(&bytes.len())
        || bytes.get(..8) != Some(MAGIC)
    {
        return Err(GeneratedTextFlowRefusal::ChunkOverflow);
    }
    let reply = u64::from_le_bytes(bytes[8..16].try_into().expect("checked reply header"));
    let payload = &bytes[HEADER_BYTES..];
    match bytes[16] {
        0 => {
            let (sequence, text) = crate::streaming_generation::view_generated_text_chunk(payload)?;
            Ok(GeneratedReplyEventView::Delta {
                reply,
                sequence,
                text,
            })
        }
        1 if payload.is_empty() => Ok(GeneratedReplyEventView::Completed { reply }),
        _ => Err(GeneratedTextFlowRefusal::ChunkOverflow),
    }
}

/// Frame a checked serialized delta, or a reply's completion, in admitted storage.
/// A failed validation leaves the destination unchanged.
pub fn encode_generated_reply_event_into(
    reply: u64,
    chunk: Option<&[u8]>,
    destination: &mut [u8],
) -> Result<usize, GeneratedTextFlowRefusal> {
    if let Some(chunk) = chunk {
        crate::streaming_generation::view_generated_text_chunk(chunk)?;
    }
    let payload = chunk.unwrap_or_default();
    let length = HEADER_BYTES + payload.len();
    let output = destination
        .get_mut(..length)
        .ok_or(GeneratedTextFlowRefusal::ChunkOverflow)?;
    output[..8].copy_from_slice(MAGIC);
    output[8..16].copy_from_slice(&reply.to_le_bytes());
    output[16] = u8::from(chunk.is_none());
    output[HEADER_BYTES..].copy_from_slice(payload);
    Ok(length)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepared_reply_output_preserves_bytes_and_refuses_before_mutating() {
        let chunk = GeneratedTextChunk::new(0, "A completed sentence.".into()).unwrap();
        let bytes = encode_generated_text_chunk(&chunk).unwrap();
        let mut output = [0x55; MAXIMUM_GENERATED_REPLY_EVENT_BYTES];
        assert!(encode_generated_reply_event_into(4, Some(b"bad"), &mut output).is_err());
        assert_eq!(output, [0x55; MAXIMUM_GENERATED_REPLY_EVENT_BYTES]);
        assert!(encode_generated_reply_event_into(4, Some(&bytes), &mut output[..16]).is_err());
        assert_eq!(output, [0x55; MAXIMUM_GENERATED_REPLY_EVENT_BYTES]);
        let end = encode_generated_reply_event_into(4, Some(&bytes), &mut output).unwrap();
        assert_eq!(
            GeneratedReplyEvent::decode(&output[..end]).unwrap(),
            GeneratedReplyEvent::Delta { reply: 4, chunk }
        );
        let end = encode_generated_reply_event_into(4, None, &mut output).unwrap();
        assert_eq!(
            GeneratedReplyEvent::decode(&output[..end]).unwrap(),
            GeneratedReplyEvent::Completed { reply: 4 }
        );
    }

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
        let borrowed = view_generated_reply_event(&encoded).unwrap();
        assert_eq!(borrowed, GeneratedReplyEventView::from(&event));
        let GeneratedReplyEventView::Delta { text, .. } = borrowed else {
            panic!("expected a borrowed delta");
        };
        assert_eq!(
            text.as_ptr(),
            encoded[encoded.len() - text.len()..].as_ptr()
        );
        assert_eq!(GeneratedReplyEvent::decode(&encoded), Ok(event));
        encoded.pop();
        assert_eq!(
            GeneratedReplyEvent::decode(&encoded),
            Err(GeneratedTextFlowRefusal::ChunkOverflow)
        );
    }
}
