//! Project the active exchange separately from prior messages and the
//! scheduler snapshot. Only a committed turn has a reply in progress.
use super::{BodyChatHistoryItem, BodyConversationalSummary, Serialize, VecDeque};

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum ConversationActivity {
    AnsweringCurrentMessage,
}

#[derive(Serialize)]
pub(super) struct Prompt<'a> {
    schema: &'static str,
    request_identity: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_turn_identity: Option<&'a str>,
    body: &'a BodyConversationalSummary,
    history: HistorySuffix<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    current_activity: Option<ConversationActivity>,
    current_message: &'a str,
    // Keep the author's interpretation of the facts next to the current turn.
    instruction: &'a str,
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
            current_activity: source_turn_identity
                .map(|_| ConversationActivity::AnsweringCurrentMessage),
            current_message,
            instruction,
        }
    }
}
