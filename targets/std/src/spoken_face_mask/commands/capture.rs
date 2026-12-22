//! Correlate delayed observations without retaining speech or a Face action.
use super::SpokenChatAction;
use crate::hosted_microphone::{FiniteCaptureSource, QualifiedRecognitionInterval};

/// An owner-local association, not a submission receipt or disclosure grant.
/// Keep it only for the bounded lifetime of the corresponding Chat row.
pub struct CapturedChatTurn {
    capture: QualifiedRecognitionInterval,
    turn: String,
}

impl SpokenChatAction {
    /// After admission, consume the exact action submitted to Chat. The owner
    /// supplies the producer selected at capture, never the inference worker.
    pub fn into_captured_turn(self, producer: FiniteCaptureSource) -> Option<CapturedChatTurn> {
        Some(CapturedChatTurn {
            capture: producer.qualify(self.interval)?,
            turn: self.message.turn_identity,
        })
    }
}

impl CapturedChatTurn {
    /// Correlation alone says nothing about consent or speaker familiarity.
    /// The current shared Face must still retain this unique human turn.
    pub fn turn_for(&self, capture: QualifiedRecognitionInterval) -> Option<&str> {
        (self.capture == capture).then_some(self.turn.as_str())
    }
}
