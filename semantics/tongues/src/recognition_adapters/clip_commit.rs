//! Pair a committed turn with the exact PCM extent used by its recognizer.
use conduit_audio::PcmClipView;
use sha2::{Digest, Sha256};

use crate::{
    committed_user_message, decode_speech_recognition_result, CommittedClipTurn,
    SpeechRecognitionResult,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipCommitRefusal {
    InvalidClip,
    InvalidRecognition,
    ClipMismatch,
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
    let (audio_digest, audio_bytes) = match &result {
        SpeechRecognitionResult::Recognized(value) => {
            (value.audio_sha256().get(), value.audio_extent_bytes())
        }
        SpeechRecognitionResult::NoSpeech(value) => {
            (value.audio_sha256().get(), value.audio_extent_bytes())
        }
    };
    let digest: [u8; 32] = Sha256::digest(encoded_clip).into();
    if digest != *audio_digest || encoded_clip.len() != *audio_bytes as usize {
        return Err(ClipCommitRefusal::ClipMismatch);
    }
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
        clip.frame_count(),
        first.start_frame(),
        message,
        first.clock_id(),
        first.sample_rate_hz(),
    )
    .map(Some)
    .map_err(|_| ClipCommitRefusal::InvalidClip)
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_plot::rust_binding::NativeRustBinding;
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
        let turn = commit_recognized_clip(&pcm, &encoded).unwrap().unwrap();
        let structured = turn.into_structured().unwrap();
        let turn = CommittedClipTurn::from_structured(structured).unwrap();
        assert_eq!(turn.message().text, "Pete, hello");
        assert_eq!((*turn.sample_clock(), *turn.first_frame()), (7, 320));
        assert_eq!((*turn.frame_count(), *turn.sample_rate_hz()), (160, 16_000));
        assert!(matches!(
            commit_recognized_clip(&clip(8), &encoded),
            Err(ClipCommitRefusal::ClipMismatch)
        ));
        let silence =
            crate::no_speech_result(digest, pcm.len() as u32, "fixture/provider@1".into()).unwrap();
        let encoded = crate::encode_speech_recognition_result(&silence).unwrap();
        assert!(commit_recognized_clip(&pcm, &encoded).unwrap().is_none());
    }
}
