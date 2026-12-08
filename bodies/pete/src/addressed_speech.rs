//! Project an explicitly addressed speech commit into Pete's sourced cognition input.

use crate::{
    PeteCognitionBatteryInput, PeteCognitionFrame, PeteCognitionRefusal, PeteCognitionSign,
    PeteCognitionUtterance,
};
use conduit_human::ExperienceTemporalPolicy;
use conduit_text::AddressSet;
use conduit_time::NativeTemporalInstant;
use conduit_tongues::{
    commit_recognized_clip, project_committed_turn_text, ClipCommitRefusal, CommittedClipTurn,
    CommittedUserMessage,
};
use sha2::{Digest, Sha256};
mod capture_clock;
pub use capture_clock::{CaptureClockAnchor, CaptureClockRefusal};

pub struct PeteAddressedSpeech {
    pub utterance: PeteCognitionUtterance,
    pub turn_identity: String,
}

impl PeteAddressedSpeech {
    /// Build a speech-only cognition frame using the observation time carried
    /// by the utterance and the full committed recognition identity.
    pub fn into_cognition_frame(
        self,
        revision: u64,
        temporal_policy: ExperienceTemporalPolicy,
    ) -> Result<PeteCognitionFrame, PeteCognitionRefusal> {
        let observed_at = self.utterance.observed_at().clone();
        PeteCognitionFrame::new(
            PeteCognitionBatteryInput::Missing,
            None,
            self.turn_identity,
            observed_at,
            revision,
            temporal_policy,
            self.utterance,
        )
        .map_err(|_| PeteCognitionRefusal::InvalidObservation)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeteRecognizedClipRefusal {
    Recognition(ClipCommitRefusal),
    CaptureClock(CaptureClockRefusal),
    Cognition(PeteCognitionRefusal),
}

/// Build a frame only for explicitly addressed speech tied to the supplied
/// clip and capture clock. The frame has no Create telemetry.
pub fn pete_frame_from_recognized_clip(
    encoded_clip: &[u8],
    encoded_result: &[u8],
    anchor: &CaptureClockAnchor,
    revision: u64,
    temporal_policy: ExperienceTemporalPolicy,
    retain: bool,
) -> Result<Option<PeteCognitionFrame>, PeteRecognizedClipRefusal> {
    let Some(turn) = commit_recognized_clip(encoded_clip, encoded_result)
        .map_err(PeteRecognizedClipRefusal::Recognition)?
    else {
        return Ok(None);
    };
    pete_frame_from_committed_clip(&turn, anchor, revision, temporal_policy, retain)
}

/// Consume the compact committed turn supplied by the selected recognizer.
/// Its capture anchor remains separate Host evidence.
pub fn pete_frame_from_committed_clip(
    turn: &CommittedClipTurn,
    anchor: &CaptureClockAnchor,
    revision: u64,
    temporal_policy: ExperienceTemporalPolicy,
    retain: bool,
) -> Result<Option<PeteCognitionFrame>, PeteRecognizedClipRefusal> {
    let observed_at = anchor
        .observation_start(
            *turn.sample_clock(),
            *turn.sample_rate_hz(),
            *turn.first_frame(),
            *turn.frame_count(),
        )
        .map_err(PeteRecognizedClipRefusal::CaptureClock)?;
    pete_addressed_speech_utterance(turn.message(), observed_at, retain)
        .map_err(PeteRecognizedClipRefusal::Cognition)?
        .map(|speech| speech.into_cognition_frame(revision, temporal_policy))
        .transpose()
        .map_err(PeteRecognizedClipRefusal::Cognition)
}

/// Use timing supplied by the selected recognition path. A committed message
/// alone does not prove when its audio was observed.
pub fn pete_addressed_speech_utterance(
    message: &CommittedUserMessage,
    observed_at: NativeTemporalInstant,
    retain: bool,
) -> Result<Option<PeteAddressedSpeech>, PeteCognitionRefusal> {
    let text = project_committed_turn_text(message)
        .map_err(|_| PeteCognitionRefusal::InvalidObservation)?;
    let addresses = AddressSet::new(&["Pete"]).expect("fixed Pete address is valid");
    let Some(utterance) = addresses.explicit_utterance(text) else {
        return Ok(None);
    };
    let sign = PeteCognitionSign::new(format!(
        "{:x}",
        Sha256::digest(message.turn_identity.as_bytes())
    ))
    .map_err(|_| PeteCognitionRefusal::InvalidObservation)?;
    PeteCognitionUtterance::new(utterance.into(), observed_at, retain, sign)
        .map(|utterance| {
            Some(PeteAddressedSpeech {
                utterance,
                turn_identity: message.turn_identity.clone(),
            })
        })
        .map_err(|_| PeteCognitionRefusal::InvalidObservation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_time::NativeTemporalScale;

    #[test]
    fn addressed_turn_retains_exact_recognition_identity_and_observed_time() {
        let observed_at = NativeTemporalInstant::new(
            "clock/test-recognition".into(),
            1,
            NativeTemporalScale::Milliseconds,
            10,
            0,
        )
        .unwrap();
        let mut message = CommittedUserMessage {
            turn_identity: format!("tongues/recognition/single-shot/{}/turn", "a".repeat(64)),
            role: "user".into(),
            source: "committed-external-speech".into(),
            text: "Pete, the label is COPPER KITE.".into(),
        };
        let admitted = pete_addressed_speech_utterance(&message, observed_at.clone(), true)
            .unwrap()
            .unwrap();
        assert_eq!(admitted.utterance.content(), "the label is COPPER KITE.");
        assert_eq!(admitted.turn_identity, message.turn_identity);
        assert_eq!(
            admitted.utterance.sign().get(),
            &format!("{:x}", Sha256::digest(message.turn_identity.as_bytes()))
        );
        assert_eq!(admitted.utterance.observed_at(), &observed_at);
        message.text = "The label is COPPER KITE.".into();
        assert!(
            pete_addressed_speech_utterance(&message, observed_at.clone(), true)
                .unwrap()
                .is_none()
        );
        message.text = "Pete, the label is COPPER KITE.".into();
        message.turn_identity = "x".repeat(257);
        assert!(matches!(
            pete_addressed_speech_utterance(&message, observed_at, true),
            Err(PeteCognitionRefusal::InvalidObservation)
        ));
    }
}

#[cfg(test)]
mod timed_clip_tests {
    use super::*;
    use conduit_audio::{
        encode_pcm_clip, PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation,
    };
    use conduit_time::NativeTemporalScale;

    #[test]
    fn committed_pete_clip_uses_capture_time_and_refuses_foreign_capture_clock() {
        let audio = PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            16_000,
            PcmChannelLayout::Mono,
            160,
            7,
            320,
            false,
        )
        .unwrap()
        .encode_frame(&[0; 320])
        .unwrap();
        let clip = encode_pcm_clip(&[&audio]).unwrap();
        let recognition = |text: &str| {
            let result = conduit_tongues::recognized_result(
                Sha256::digest(&clip).into(),
                clip.len() as u32,
                "fixture/provider@1".into(),
                text.into(),
            )
            .unwrap();
            conduit_tongues::encode_speech_recognition_result(&result).unwrap()
        };
        let scene = NativeTemporalInstant::new(
            "clock/motherbrain-fixture".into(),
            1,
            NativeTemporalScale::Milliseconds,
            10_000,
            2,
        )
        .unwrap();
        let anchor = CaptureClockAnchor::new(7, 16_000, 0, 1_000, scene.clone(), 3).unwrap();
        let foreign = CaptureClockAnchor::new(8, 16_000, 0, 1_000, scene, 3).unwrap();
        let frame = |result: &[u8], anchor: &CaptureClockAnchor| {
            pete_frame_from_recognized_clip(
                &clip,
                result,
                anchor,
                1,
                ExperienceTemporalPolicy::new(5_000, 10_000).unwrap(),
                false,
            )
        };
        let result = recognition("Pete, hello");
        let admitted = frame(&result, &anchor).unwrap().unwrap();
        use conduit_plot::rust_binding::NativeRustBinding;
        let committed = commit_recognized_clip(&clip, &result).unwrap().unwrap();
        let encoded = committed.encode().unwrap();
        let decoded = CommittedClipTurn::decode(&encoded).unwrap();
        let relocated = pete_frame_from_committed_clip(
            &decoded,
            &anchor,
            1,
            ExperienceTemporalPolicy::new(5_000, 10_000).unwrap(),
            false,
        )
        .unwrap()
        .unwrap();
        assert_eq!(relocated.utterance(), admitted.utterance());
        let utterance = admitted.utterance();
        assert_eq!(utterance.content(), "hello");
        assert_eq!(
            utterance.observed_at().clock_basis(),
            "clock/motherbrain-fixture"
        );
        assert_eq!(*utterance.observed_at().ticks(), 10_020);
        assert_eq!(*utterance.observed_at().uncertainty_ticks(), 5);
        assert!(frame(&recognition("Hello everybody"), &anchor)
            .unwrap()
            .is_none());
        assert!(matches!(
            frame(&result, &foreign),
            Err(PeteRecognizedClipRefusal::CaptureClock(
                CaptureClockRefusal::DifferentClock
            ))
        ));
    }
}
