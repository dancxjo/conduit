//! Finite reply boundaries within a continuing model request Flow.
use crate::{
    decode_generated_text_chunk, GeneratedTextFlowRefusal, GeneratedTurnEvent,
    MAXIMUM_GENERATED_TEXT_CHUNK_VALUE_BYTES,
};

pub const GENERATED_TURN_EVENT_VALUE_KIND: &str = "llm/generated-turn-event@1";
pub const MAXIMUM_GENERATED_TURNS: u16 = 4;
pub const MAXIMUM_GENERATED_TURN_EVENT_BYTES: usize = 2 + MAXIMUM_GENERATED_TEXT_CHUNK_VALUE_BYTES;

/// The turn number is little endian. An absent payload acknowledges normal
/// provider completion. A present payload is the canonical chunk unchanged.
/// A failed or cancelled provider call must never produce the empty payload.
pub fn encode_generated_turn_event_into(
    ordinal: u16,
    chunk: Option<&[u8]>,
    output: &mut [u8],
) -> Result<usize, GeneratedTextFlowRefusal> {
    let payload = chunk.unwrap_or_default();
    let length = 2 + payload.len();
    if !(1..=MAXIMUM_GENERATED_TURNS).contains(&ordinal)
        || length > MAXIMUM_GENERATED_TURN_EVENT_BYTES
        || length > output.len()
        || chunk.is_some_and(<[u8]>::is_empty)
    {
        return Err(GeneratedTextFlowRefusal::ChunkOverflow);
    }
    output[..2].copy_from_slice(&ordinal.to_le_bytes());
    output[2..length].copy_from_slice(payload);
    Ok(length)
}

pub fn decode_generated_turn_event(
    encoded: &[u8],
) -> Result<GeneratedTurnEvent, GeneratedTextFlowRefusal> {
    let [low, high, payload @ ..] = encoded else {
        return Err(GeneratedTextFlowRefusal::ChunkOverflow);
    };
    let ordinal = u16::from_le_bytes([*low, *high]);
    if !(1..=MAXIMUM_GENERATED_TURNS).contains(&ordinal) {
        return Err(GeneratedTextFlowRefusal::WrongSequence);
    }
    if payload.is_empty() {
        return GeneratedTurnEvent::completed(ordinal)
            .map_err(|_| GeneratedTextFlowRefusal::WrongSequence);
    }
    GeneratedTurnEvent::chunk(decode_generated_text_chunk(payload)?, ordinal)
        .map_err(|_| GeneratedTextFlowRefusal::ChunkOverflow)
}
