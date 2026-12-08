//! Borrow the clip and result fields when composing one committed speech turn.
use super::{validate_clip_identity, ClipCommitRefusal, SpeechRecognitionResult};
use crate::generated::COMMITTEDCLIPTURN_SEMANTIC_TYPE;
use conduit_audio::{PcmClipView, MAXIMUM_PCM_CLIP_FRAMES};
use conduit_core::{BorrowedStructuredValue as Value, PreparedLinkedStructuredComposer};

const TURN_PREFIX: &str = "tongues/";
const TURN_SUFFIX: &str = "/turn";
const SEGMENT_PREFIX: &str = super::super::RECOGNITION_SEGMENT_PREFIX;

pub(super) fn encode(
    encoded_clip: &[u8],
    result: SpeechRecognitionResult,
    output: &mut Vec<u8>,
) -> Result<bool, ClipCommitRefusal> {
    let clip = PcmClipView::decode(encoded_clip).map_err(|_| ClipCommitRefusal::InvalidClip)?;
    validate_clip_identity(encoded_clip, &result)?;
    let SpeechRecognitionResult::Recognized(result) = result else {
        output.clear();
        return Ok(false);
    };
    let text = result.text().get();
    if text.is_empty() || text.len() > crate::MAXIMUM_RECOGNIZED_TEXT_BYTES {
        return Err(ClipCommitRefusal::InvalidRecognition);
    }
    let first = clip
        .frames()
        .next()
        .ok_or(ClipCommitRefusal::InvalidClip)?
        .header;
    // The wire composer validates exact primitive types. Preserve the
    // CommittedClipTurn refinements on those fields before encoding.
    if first.clock_id() == 0
        || !(1..=MAXIMUM_PCM_CLIP_FRAMES).contains(&clip.frame_count())
        || !(8_000..=192_000).contains(&first.sample_rate_hz())
    {
        return Err(ClipCommitRefusal::InvalidClip);
    }
    let mut identity = [0; TURN_PREFIX.len() + SEGMENT_PREFIX.len() + 64 + TURN_SUFFIX.len()];
    let mut writer = &mut identity[..];
    use std::io::Write;
    write!(
        writer,
        "{TURN_PREFIX}{SEGMENT_PREFIX}{:x}{TURN_SUFFIX}",
        super::super::recognition_segment_digest(
            result.audio_sha256().get(),
            result.provider_identity().get(),
        ),
    )
    .map_err(|_| ClipCommitRefusal::OutputBound)?;

    // Field order is the generated canonical schema order.
    let message = [
        Value::Leaf(b"user"),
        Value::Leaf(b"committed-external-speech"),
        Value::Leaf(text.as_bytes()),
        Value::Leaf(&identity),
    ];
    let first_frame = first.start_frame().to_le_bytes();
    let frame_count = clip.frame_count().to_le_bytes();
    let clock = first.clock_id().to_le_bytes();
    let rate = first.sample_rate_hz().to_le_bytes();
    let fields = [
        Value::Leaf(&first_frame),
        Value::Leaf(&frame_count),
        Value::Record(&message),
        Value::Leaf(&clock),
        Value::Leaf(&rate),
    ];
    let maximum = super::MAXIMUM_COMMITTED_CLIP_TURN_BYTES as usize;
    let composer = PreparedLinkedStructuredComposer::new(COMMITTEDCLIPTURN_SEMANTIC_TYPE, maximum)
        .map_err(|_| ClipCommitRefusal::OutputBound)?;
    let previous = output.len();
    output.resize(output.capacity().min(maximum).max(previous), 0);
    let extent = maximum.min(output.len());
    match composer.encode_into(Value::Record(&fields), &mut output[..extent]) {
        Ok(encoded) => {
            let length = encoded.len();
            output.truncate(length);
            Ok(true)
        }
        Err(_) => {
            output.truncate(previous);
            Err(ClipCommitRefusal::OutputBound)
        }
    }
}
