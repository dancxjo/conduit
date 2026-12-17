//! Bounded conversation history and model-facing requests for Body Chat.
use alloc::{collections::VecDeque, format};
use serde::{Serialize, Serializer};
use sha2::{Digest, Sha256};

use super::{
    decode_body_conversation_context, BodyChatGenerationRequest, MAXIMUM_BODY_CHAT_CONTEXT_BYTES,
    MAXIMUM_BODY_CHAT_HISTORY_ITEMS, MAXIMUM_BODY_CHAT_PROMPT_BYTES,
};
use crate::{
    BodyChatHistoryItem, BodyChatMessage, BodyChatRefusal, BodyChatRole, BodyChatRoleForm,
    BodyConversationalSummary,
};
use conduit_body::BodyConversationContextBasis;

const BODY_CHAT_INSTRUCTION: &str = concat!(
    "Answer the final question briefly as this Body. Your name is body.display_name. ",
    "Use current body evidence for facts about identity and activities. ",
    "History is prior conversation and may contain mistakes. ",
    "Describe only specific activities supported by the evidence. ",
    "Use everyday language. If only the conversation is evident, say you are in a conversation."
);

#[derive(Serialize)]
struct Prompt<'a> {
    schema: &'static str,
    instruction: &'static str,
    question: &'a str,
    data: PromptEvidence<'a>,
}

#[derive(Serialize)]
struct PromptEvidence<'a> {
    request_identity: &'a str,
    body: &'a BodyConversationalSummary,
    history: PromptHistory<'a>,
}

struct PromptHistory<'a> {
    items: &'a VecDeque<BodyChatHistoryItem>,
    omitted: usize,
}

impl Serialize for PromptHistory<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.items.iter().skip(self.omitted))
    }
}

#[derive(Clone, Debug)]
struct PromptContext {
    basis: BodyConversationContextBasis,
    summary: BodyConversationalSummary,
    digest: [u8; 32],
}

impl PromptContext {
    fn decode(encoded: &[u8]) -> Result<Self, BodyChatRefusal> {
        let context = decode_body_conversation_context(encoded)?;
        let summary = BodyConversationalSummary::project(&context)?;
        let digest = Sha256::digest(summary.canonical_bytes()?).into();
        Ok(Self {
            basis: context.basis,
            summary,
            digest,
        })
    }
}

#[derive(Clone, Debug)]
pub struct BodyChatPromptState {
    context: Option<PromptContext>,
    history: VecDeque<BodyChatHistoryItem>,
    maximum_history_items: usize,
}

impl BodyChatPromptState {
    pub fn new(
        encoded_context: &[u8],
        maximum_history_items: usize,
    ) -> Result<Self, BodyChatRefusal> {
        if encoded_context.len() > MAXIMUM_BODY_CHAT_CONTEXT_BYTES {
            return Err(BodyChatRefusal::ContextBoundExceeded);
        }
        let mut state = Self::prepare(maximum_history_items)?;
        state.replace_context(encoded_context)?;
        Ok(state)
    }

    /// Reserve the bounded history before a selected context is available.
    pub fn prepare(maximum_history_items: usize) -> Result<Self, BodyChatRefusal> {
        if maximum_history_items == 0 || maximum_history_items > MAXIMUM_BODY_CHAT_HISTORY_ITEMS {
            return Err(BodyChatRefusal::HistoryBoundExceeded);
        }
        Ok(Self {
            context: None,
            history: VecDeque::with_capacity(maximum_history_items),
            maximum_history_items,
        })
    }

    pub fn replace_context(&mut self, encoded_context: &[u8]) -> Result<(), BodyChatRefusal> {
        self.context = Some(PromptContext::decode(encoded_context)?);
        Ok(())
    }

    pub fn request(
        &mut self,
        message: &[u8],
    ) -> Result<BodyChatGenerationRequest, BodyChatRefusal> {
        let message = decode_message(message)?;
        let context = self
            .context
            .as_ref()
            .ok_or(BodyChatRefusal::MalformedContext)?;
        let context_basis = context.basis.clone();
        let model_context_sha256 = context.digest;
        let mut omitted = 0;
        let (request_identity, encoded_request) = loop {
            let mut digest = Sha256::new();
            digest.update(b"conduit-body-chat-request-v1\0");
            digest.update(model_context_sha256);
            digest.update(message.get().as_bytes());
            for item in self.history.iter().skip(omitted) {
                digest.update(BodyChatRoleForm::encode(*item.role()));
                digest.update(item.text().get().as_bytes());
            }
            let request_identity = format!("body-chat-request/{:x}", digest.finalize());
            let prompt = Prompt {
                schema: "conduit.ai/generation-context@2",
                instruction: BODY_CHAT_INSTRUCTION,
                question: message.get(),
                data: PromptEvidence {
                    request_identity: &request_identity,
                    body: &context.summary,
                    history: PromptHistory { items: &self.history, omitted },
                },
            };
            let encoded = serde_json::to_vec(&prompt).map_err(|_| BodyChatRefusal::Encoding)?;
            if encoded.len() <= MAXIMUM_BODY_CHAT_PROMPT_BYTES {
                break (request_identity, encoded);
            }
            if omitted == self.history.len() {
                return Err(BodyChatRefusal::PromptBoundExceeded);
            }
            omitted += 1;
        };
        self.push(
            BodyChatHistoryItem::new(BodyChatRole::Human, message)
                .map_err(|_| BodyChatRefusal::MessageBoundExceeded)?,
        );
        Ok(BodyChatGenerationRequest {
            request_identity,
            context_basis,
            model_context_sha256,
            encoded_request,
        })
    }

    pub fn record_response(&mut self, response: &[u8]) -> Result<(), BodyChatRefusal> {
        if self.context.is_none() {
            return Err(BodyChatRefusal::MalformedContext);
        }
        let response = decode_message(response)?;
        self.push(
            BodyChatHistoryItem::new(BodyChatRole::Body, response)
                .map_err(|_| BodyChatRefusal::MessageBoundExceeded)?,
        );
        Ok(())
    }

    pub fn history(&self) -> &VecDeque<BodyChatHistoryItem> {
        &self.history
    }
    fn push(&mut self, item: BodyChatHistoryItem) {
        if self.history.len() == self.maximum_history_items {
            self.history.pop_front();
        }
        self.history.push_back(item);
    }
}

fn decode_message(bytes: &[u8]) -> Result<BodyChatMessage, BodyChatRefusal> {
    if bytes.is_empty() {
        return Err(BodyChatRefusal::EmptyMessage);
    }
    let text = core::str::from_utf8(bytes).map_err(|_| BodyChatRefusal::MalformedContext)?;
    BodyChatMessage::new(text.into()).map_err(|_| BodyChatRefusal::MessageBoundExceeded)
}
