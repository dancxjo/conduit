//! Pair a committed turn with the exact PCM extent used by its recognizer.
use conduit_audio::PcmClipView;
use conduit_plot::rust_binding::NativeRustBinding;
use sha2::{Digest, Sha256};

mod borrowed_turn;

use crate::{
    committed_user_message, decode_speech_recognition_result, CommittedClipTurn,
    SpeechRecognitionResult,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipCommitRefusal {
    InvalidClip,
    InvalidRecognition,
    ClipMismatch,
    OutputBound,
}

/// Maximum encoded committed turn returned by the recognizing Host Call.
pub const MAXIMUM_COMMITTED_CLIP_TURN_BYTES: u32 = 4_096;

/// Complete a recognition window without forwarding its PCM bytes.
/// Silence completes the operation without emitting a value.
pub fn encode_recognized_clip_completion(
    encoded_clip: &[u8],
    encoded_result: &[u8],
) -> Result<Option<Vec<u8>>, ClipCommitRefusal> {
    encode_committed_turn(commit_recognized_clip(encoded_clip, encoded_result)?)
}

/// Encode one committed turn directly from the recognizing Host Call.
pub fn encode_recognized_clip_result(
    encoded_clip: &[u8],
    result: SpeechRecognitionResult,
) -> Result<Option<Vec<u8>>, ClipCommitRefusal> {
    let clip = PcmClipView::decode(encoded_clip).map_err(|_| ClipCommitRefusal::InvalidClip)?;
    encode_committed_turn(commit_clip_result(&clip, encoded_clip, result)?)
}

/// Encode a committed turn in storage already reserved for its Host Call.
pub fn encode_recognized_clip_result_into(
    encoded_clip: &[u8],
    result: SpeechRecognitionResult,
    output: &mut Vec<u8>,
) -> Result<bool, ClipCommitRefusal> {
    match &result {
        SpeechRecognitionResult::Recognized(value) => encode_recognized_clip_transcript_into(
            encoded_clip,
            value.audio_sha256().get(),
            *value.audio_extent_bytes(),
            value.provider_identity().get(),
            value.text().get(),
            output,
        ),
        SpeechRecognitionResult::NoSpeech(value) => encode_recognized_clip_transcript_into(
            encoded_clip,
            value.audio_sha256().get(),
            *value.audio_extent_bytes(),
            value.provider_identity().get(),
            "",
            output,
        ),
    }
}

/// Compose the provider's borrowed transcript and exact captured clip.
pub fn encode_recognized_clip_transcript_into(
    encoded_clip: &[u8],
    audio_sha256: &[u8; 32],
    audio_extent_bytes: u32,
    provider_identity: &str,
    transcript: &str,
    output: &mut Vec<u8>,
) -> Result<bool, ClipCommitRefusal> {
    borrowed_turn::encode(
        encoded_clip,
        audio_sha256,
        audio_extent_bytes,
        provider_identity,
        transcript,
        output,
    )
}

fn encode_committed_turn(
    turn: Option<CommittedClipTurn>,
) -> Result<Option<Vec<u8>>, ClipCommitRefusal> {
    let Some(turn) = turn else {
        return Ok(None);
    };
    let encoded = turn.encode().map_err(|_| ClipCommitRefusal::OutputBound)?;
    if encoded.len() > MAXIMUM_COMMITTED_CLIP_TURN_BYTES as usize {
        return Err(ClipCommitRefusal::OutputBound);
    }
    Ok(Some(encoded))
}

/// Keep the audio clock and sample extent in their original domain. A
/// relationship to a Host clock must come from the capture path.
pub fn commit_recognized_clip(
    encoded_clip: &[u8],
    encoded_result: &[u8],
) -> Result<Option<CommittedClipTurn>, ClipCommitRefusal> {
    let clip = PcmClipView::decode(encoded_clip).map_err(|_| ClipCommitRefusal::InvalidClip)?;
    let result = decode_speech_recognition_result(encoded_result)
        .map_err(|_| ClipCommitRefusal::InvalidRecognition)?;
    commit_clip_result(&clip, encoded_clip, result)
}

fn commit_clip_result(
    clip: &PcmClipView<'_>,
    encoded_clip: &[u8],
    result: SpeechRecognitionResult,
) -> Result<Option<CommittedClipTurn>, ClipCommitRefusal> {
    validate_clip_identity(encoded_clip, &result)?;
    let event = super::event_from_recognition_result(result);
    let Some(message) =
        committed_user_message(&event).map_err(|_| ClipCommitRefusal::InvalidRecognition)?
    else {
        return Ok(None);
    };
    let first = clip
        .frames()
        .next()
        .expect("validated nonempty PCM clip")
        .header;
    CommittedClipTurn::new(
        first.start_frame(),
        clip.frame_count(),
        message,
        first.clock_id(),
        first.sample_rate_hz(),
    )
    .map(Some)
    .map_err(|_| ClipCommitRefusal::InvalidClip)
}

fn validate_clip_identity(
    encoded_clip: &[u8],
    result: &SpeechRecognitionResult,
) -> Result<(), ClipCommitRefusal> {
    let (audio_digest, audio_bytes) = match result {
        SpeechRecognitionResult::Recognized(value) => {
            (value.audio_sha256().get(), value.audio_extent_bytes())
        }
        SpeechRecognitionResult::NoSpeech(value) => {
            (value.audio_sha256().get(), value.audio_extent_bytes())
        }
    };
    validate_clip_extent(encoded_clip, audio_digest, *audio_bytes)
}

fn validate_clip_extent(
    encoded_clip: &[u8],
    audio_digest: &[u8; 32],
    audio_bytes: u32,
) -> Result<(), ClipCommitRefusal> {
    let digest: [u8; 32] = Sha256::digest(encoded_clip).into();
    if digest != *audio_digest || encoded_clip.len() != audio_bytes as usize {
        return Err(ClipCommitRefusal::ClipMismatch);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_audio::{
        encode_pcm_clip, PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation,
    };

    fn clip(clock: u64) -> Vec<u8> {
        let frame = PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            16_000,
            PcmChannelLayout::Mono,
            160,
            clock,
            320,
            false,
        )
        .unwrap()
        .encode_frame(&[0; 320])
        .unwrap();
        encode_pcm_clip(&[&frame]).unwrap()
    }

    #[test]
    fn commit_retains_clip_extent_and_refuses_an_unrelated_clock() {
        let pcm = clip(7);
        let digest = Sha256::digest(&pcm).into();
        let result = crate::recognized_result(
            digest,
            pcm.len() as u32,
            "fixture/provider@1".into(),
            "Pete, hello".into(),
        )
        .unwrap();
        let encoded = crate::encode_speech_recognition_result(&result).unwrap();
        let output = encode_recognized_clip_completion(&pcm, &encoded)
            .unwrap()
            .unwrap();
        assert_eq!(
            encode_recognized_clip_result(&pcm, result.clone())
                .unwrap()
                .as_deref(),
            Some(output.as_slice()),
        );
        let mut short = Vec::with_capacity(output.len() - 1);
        short.push(99);
        assert_eq!(
            encode_recognized_clip_result_into(&pcm, result.clone(), &mut short),
            Err(ClipCommitRefusal::OutputBound),
        );
        assert_eq!(short, [99]);
        let mut prepared = Vec::with_capacity(output.len());
        let allocation = prepared.as_ptr();
        assert_eq!(
            encode_recognized_clip_result_into(&pcm, result, &mut prepared),
            Ok(true),
        );
        assert_eq!(prepared, output);
        assert_eq!(prepared.as_ptr(), allocation);
        assert!(output.len() <= MAXIMUM_COMMITTED_CLIP_TURN_BYTES as usize);
        let turn = CommittedClipTurn::decode(&output).unwrap();
        assert_eq!(turn.message().text, "Pete, hello");
        assert_eq!((*turn.sample_clock(), *turn.first_frame()), (7, 320));
        assert_eq!((*turn.frame_count(), *turn.sample_rate_hz()), (160, 16_000));
        assert!(matches!(
            encode_recognized_clip_completion(&clip(8), &encoded),
            Err(ClipCommitRefusal::ClipMismatch)
        ));
        let silence =
            crate::no_speech_result(digest, pcm.len() as u32, "fixture/provider@1".into()).unwrap();
        let encoded = crate::encode_speech_recognition_result(&silence).unwrap();
        assert!(encode_recognized_clip_completion(&pcm, &encoded)
            .unwrap()
            .is_none());
    }
}
