//! Project the active exchange separately from prior messages and the
//! scheduler snapshot. Only a committed turn has a reply in progress.
use super::{BodyChatHistoryItem, BodyConversationalSummary, Serialize, VecDeque};

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum ConversationActivity {
    AnsweringCurrentMessage,
}

pub(super) struct Prompt<'a> {
    schema: &'static str,
    request_identity: &'a str,
    source_turn_identity: Option<&'a str>,
    body: &'a BodyConversationalSummary,
    history: HistorySuffix<'a>,
    current_message: &'a str,
    // Keep the author's interpretation of the facts next to the current turn.
    instruction: &'a str,
}

impl Serialize for Prompt<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let committed = self.source_turn_identity.is_some();
        let mut record = serializer.serialize_struct("Prompt", if committed { 8 } else { 6 })?;
        record.serialize_field("schema", self.schema)?;
        record.serialize_field("request_identity", self.request_identity)?;
        if let Some(turn) = self.source_turn_identity {
            record.serialize_field("source_turn_identity", turn)?;
        }
        record.serialize_field("body", self.body)?;
        record.serialize_field("history", &self.history)?;
        if committed {
            // End with the active exchange, after background and guidance.
            record.serialize_field("instruction", self.instruction)?;
            record.serialize_field(
                "current_activity",
                &ConversationActivity::AnsweringCurrentMessage,
            )?;
            record.serialize_field("current_message", self.current_message)?;
        } else {
            // Keep the original uncommitted wire contract byte-for-byte.
            record.serialize_field("current_message", self.current_message)?;
            record.serialize_field("instruction", self.instruction)?;
        }
        record.end()
    }
}

struct HistorySuffix<'a> {
    history: &'a VecDeque<BodyChatHistoryItem>,
    skip: usize,
}

impl Serialize for HistorySuffix<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.history.iter().skip(self.skip))
    }
}

impl<'a> Prompt<'a> {
    pub(super) fn new(
        request_identity: &'a str,
        source_turn_identity: Option<&'a str>,
        body: &'a BodyConversationalSummary,
        (history, skip): (&'a VecDeque<BodyChatHistoryItem>, usize),
        current_message: &'a str,
        instruction: &'a str,
    ) -> Self {
        Self {
            schema: if source_turn_identity.is_some() {
                "conduit.body/chat-prompt-value@5"
            } else {
                "conduit.body/chat-prompt-value@4"
            },
            request_identity,
            source_turn_identity,
            body,
            history: HistorySuffix { history, skip },
            current_message,
            instruction,
        }
    }
}
