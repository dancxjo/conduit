//! Bounded owner-local timing for the current spoken Chat turn.
use super::{CommittedTurn, Instant};

pub(super) struct ReplyTiming {
    pub(super) sequence: u64,
    pub(super) recognized: Instant,
    pub(super) admitted: Instant,
    pub(super) readable: Option<Instant>,
    pub(super) terminal: Option<Instant>,
}

impl ReplyTiming {
    fn receipt(&self) -> serde_json::Value {
        let millis =
            |from: Instant, through: Instant| through.saturating_duration_since(from).as_millis();
        serde_json::json!({
            "recognition_fore_sequence": self.sequence,
            "recognition_fore_to_chat_admission_millis": millis(self.recognized, self.admitted),
            "chat_admission_to_readable_reply_millis": self.readable.map(|when| millis(self.admitted, when)),
            "recognition_fore_to_reply_terminal_millis": self.terminal.map(|when| millis(self.recognized, when)),
        })
    }
}

impl CommittedTurn {
    pub(in super::super) fn append_receipts(&self, receipt: &mut Option<serde_json::Value>) {
        for (name, value) in [
            ("reading", self.reading_receipt()),
            ("returned_text", self.returned_text_receipt()),
            (
                "reply_timing",
                self.reply_timing.as_ref().map(ReplyTiming::receipt),
            ),
        ] {
            if let Some(value) = value {
                receipt.get_or_insert_with(|| serde_json::json!({}))[name] = value;
            }
        }
    }
}
