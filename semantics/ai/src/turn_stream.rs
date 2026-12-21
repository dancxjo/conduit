//! Finite reply boundaries within a continuing model request Flow.
use crate::{
    streaming_generation::borrowed_chunk, GeneratedTextChunk, GeneratedTextFlowRefusal,
    GeneratedTurnEvent, MAXIMUM_GENERATED_TEXT_CHUNK_VALUE_BYTES,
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
    match borrow_generated_turn_event(encoded)? {
        GeneratedTurnView::Completed { turn } => {
            GeneratedTurnEvent::completed(turn).map_err(|_| GeneratedTextFlowRefusal::WrongSequence)
        }
        GeneratedTurnView::Chunk {
            turn,
            sequence,
            text,
        } => {
            let delta = GeneratedTextChunk::new(sequence, text.into())
                .map_err(|_| GeneratedTextFlowRefusal::ChunkOverflow)?;
            GeneratedTurnEvent::chunk(delta, turn)
                .map_err(|_| GeneratedTextFlowRefusal::ChunkOverflow)
        }
    }
}

/// A checked view into a single canonical event. The caller retains the input.
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum GeneratedTurnView<'a> {
    Chunk {
        turn: u16,
        sequence: u64,
        text: &'a str,
    },
    Completed {
        turn: u16,
    },
}

pub fn borrow_generated_turn_event(
    encoded: &[u8],
) -> Result<GeneratedTurnView<'_>, GeneratedTextFlowRefusal> {
    let [low, high, payload @ ..] = encoded else {
        return Err(GeneratedTextFlowRefusal::ChunkOverflow);
    };
    let ordinal = u16::from_le_bytes([*low, *high]);
    if !(1..=MAXIMUM_GENERATED_TURNS).contains(&ordinal) {
        return Err(GeneratedTextFlowRefusal::WrongSequence);
    }
    if payload.is_empty() {
        return Ok(GeneratedTurnView::Completed { turn: ordinal });
    }
    let (sequence, text) = borrowed_chunk(payload)?;
    Ok(GeneratedTurnView::Chunk {
        turn: ordinal,
        sequence,
        text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turn_view_borrows_exact_utf8_and_preserves_refusals() {
        let text = " autumn 🍂";
        let sequence = crate::MAXIMUM_GENERATED_TEXT_CHUNKS - 1;
        let chunk = GeneratedTextChunk::new(sequence, text.into()).unwrap();
        let payload = crate::encode_generated_text_chunk(&chunk).unwrap();
        let mut wire = [0; MAXIMUM_GENERATED_TURN_EVENT_BYTES];
        let turn = MAXIMUM_GENERATED_TURNS;
        let n = encode_generated_turn_event_into(turn, Some(&payload), &mut wire).unwrap();
        let GeneratedTurnView::Chunk {
            turn: ordinal,
            sequence: index,
            text: borrowed,
        } = borrow_generated_turn_event(&wire[..n]).unwrap()
        else {
            panic!("expected chunk")
        };
        assert_eq!((ordinal, index, borrowed), (turn, sequence, text));
        assert_eq!(borrowed.as_ptr(), wire[n - text.len()..].as_ptr());
        assert_eq!(
            borrow_generated_turn_event(&wire[..2]),
            Ok(GeneratedTurnView::Completed { turn })
        );
        for size in (0..n).filter(|size| *size != 2) {
            assert!(borrow_generated_turn_event(&wire[..size]).is_err());
        }
        for (offset, value, expected) in [
            (0, 0, GeneratedTextFlowRefusal::WrongSequence),
            (2, 0, GeneratedTextFlowRefusal::ChunkOverflow),
            (17, 1, GeneratedTextFlowRefusal::ChunkCountOverflow),
            (n - 1, 0xff, GeneratedTextFlowRefusal::ChunkOverflow),
        ] {
            let mut broken = wire;
            broken[offset] = value;
            assert_eq!(borrow_generated_turn_event(&broken[..n]), Err(expected));
            assert_eq!(
                decode_generated_turn_event(&broken[..n]).unwrap_err(),
                expected
            );
        }
    }
}
