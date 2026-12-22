//! Route one recognition result using evidence from the selected local speaker.

use super::{BoundPlaybackEcho, PlaybackEchoEvidenceRefusal, PlaybackEchoSummary};
use conduit_tongues::{
    decode_speech_recognition_result, recognition_result_to_terminal_event, SpeechRecognitionResult,
};

/// Limits reviewed for the selected speaker, microphone and acoustic profile.
/// There is no implicit threshold shared across rooms or playback gains.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaybackEchoTurnLimits {
    pub minimum_projected_frames: u32,
    pub minimum_projected_power_permille: u16,
    pub maximum_residual_power_permille: u16,
    /// A reviewed lower bound before overlapping speech can reach addressing.
    pub minimum_addressing_residual_power_permille: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackEchoTurnRefusal {
    InvalidLimits,
    InvalidRecognition,
    Evidence(PlaybackEchoEvidenceRefusal),
    InvalidEvent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackEchoTurnDisposition {
    NoSpeech,
    EchoCorrelated,
    UnresolvedPlaybackOverlap,
    EligibleForAddressing,
}

pub struct PlaybackEchoTurn<'a> {
    /// Exact provider representation remains available to perception.
    pub recognition: &'a [u8],
    pub echo: PlaybackEchoSummary,
    pub disposition: PlaybackEchoTurnDisposition,
    interval: super::RecognitionInterval,
    /// Only this event enters the ordinary addressing/commit path.
    user_event: Option<Vec<u8>>,
}

impl PlaybackEchoTurn<'_> {
    pub fn interval(&self) -> super::RecognitionInterval {
        self.interval
    }

    pub fn user_event(&self) -> Option<&[u8]> {
        self.user_event.as_deref()
    }
}

impl PlaybackEchoTurnLimits {
    /// Correlate against the currently selected Body speaker for this capture.
    /// Acoustic dominance can withhold a candidate. Passing this gate leaves
    /// address and ordinary user-turn commitment with their existing owners.
    pub fn route<'a>(
        self,
        recognition: &'a [u8],
        reference: &BoundPlaybackEcho,
    ) -> Result<PlaybackEchoTurn<'a>, PlaybackEchoTurnRefusal> {
        use PlaybackEchoTurnDisposition as Disposition;
        use PlaybackEchoTurnRefusal as Refusal;
        if self.minimum_projected_frames == 0
            || self.minimum_projected_frames > conduit_audio::MAXIMUM_PCM_CLIP_FRAMES
            || !(1..=1_000).contains(&self.minimum_projected_power_permille)
            || self.maximum_residual_power_permille >= self.minimum_projected_power_permille
            || self.minimum_addressing_residual_power_permille
                <= self.maximum_residual_power_permille
            || self.minimum_addressing_residual_power_permille > 1_000
        {
            return Err(Refusal::InvalidLimits);
        }
        let result = decode_speech_recognition_result(recognition)
            .map_err(|_| Refusal::InvalidRecognition)?;
        let echo = reference
            .match_recognition_result(&result)
            .map_err(Refusal::Evidence)?;
        let disposition = match result {
            SpeechRecognitionResult::NoSpeech(_) => Disposition::NoSpeech,
            SpeechRecognitionResult::Recognized(_) if self.dominant_echo(echo) => {
                Disposition::EchoCorrelated
            }
            SpeechRecognitionResult::Recognized(_) if self.unresolved_overlap(echo) => {
                Disposition::UnresolvedPlaybackOverlap
            }
            SpeechRecognitionResult::Recognized(_) => Disposition::EligibleForAddressing,
        };
        let user_event = if disposition == Disposition::EligibleForAddressing {
            Some(
                recognition_result_to_terminal_event(recognition)
                    .map_err(|_| Refusal::InvalidEvent)?,
            )
        } else {
            None
        };
        Ok(PlaybackEchoTurn {
            interval: reference.interval(),
            recognition,
            echo,
            disposition,
            user_event,
        })
    }

    fn unresolved_overlap(self, echo: PlaybackEchoSummary) -> bool {
        echo.playback_reference_frames > 0
            && (echo.projected_frames < u64::from(self.minimum_projected_frames)
                || 1_000 * echo.residual_energy
                    < u64::from(self.minimum_addressing_residual_power_permille) * echo.raw_energy)
    }

    fn dominant_echo(self, echo: PlaybackEchoSummary) -> bool {
        echo.raw_energy > 0
            && echo.projected_frames >= u64::from(self.minimum_projected_frames)
            && 1_000 * echo.projected_raw_energy
                >= u64::from(self.minimum_projected_power_permille) * echo.raw_energy
            && 1_000 * echo.residual_energy
                <= u64::from(self.maximum_residual_power_permille) * echo.raw_energy
    }
}
