//! Installed prompt history uses a finite ring allocated before execution.
use super::{decode_body_conversation_context, BodyChatMessage, BodyChatRefusal, BodyChatRole};
use super::{message_text, prompt_encoding, BodyConversationalSummary};
use super::{MAXIMUM_BODY_CHAT_HISTORY_ITEMS, MAXIMUM_BODY_CHAT_PROMPT_BYTES};
use alloc::{boxed::Box, vec::Vec};
use sha2::{Digest, Sha256};

struct Slot {
    role: BodyChatRole,
    bytes: [u8; BodyChatMessage::MAXIMUM_BYTES],
    length: usize,
}

impl Slot {
    const EMPTY: Self = Self {
        role: BodyChatRole::Human,
        bytes: [0; BodyChatMessage::MAXIMUM_BYTES],
        length: 0,
    };

    fn view(&self) -> prompt_encoding::HistoryItem<'_> {
        prompt_encoding::HistoryItem {
            role: self.role,
            text: core::str::from_utf8(&self.bytes[..self.length])
                .expect("retained text was validated"),
        }
    }
}

pub struct PreparedBodyChatPrompt {
    context: Option<(BodyConversationalSummary, [u8; 32])>,
    history: Box<[Slot]>,
    oldest: usize,
    length: usize,
}

impl PreparedBodyChatPrompt {
    pub fn prepare(history_items: usize) -> Result<Self, BodyChatRefusal> {
        if history_items == 0 || history_items > MAXIMUM_BODY_CHAT_HISTORY_ITEMS {
            return Err(BodyChatRefusal::HistoryBoundExceeded);
        }
        let mut history = Vec::with_capacity(history_items);
        history.resize_with(history_items, || Slot::EMPTY);
        Ok(Self {
            context: None,
            history: history.into_boxed_slice(),
            oldest: 0,
            length: 0,
        })
    }

    pub fn replace_context(&mut self, encoded: &[u8]) -> Result<(), BodyChatRefusal> {
        let context = decode_body_conversation_context(encoded)?;
        let summary = BodyConversationalSummary::project(&context)?;
        let digest = Sha256::digest(summary.canonical_bytes()?).into();
        self.context = Some((summary, digest));
        Ok(())
    }

    pub fn has_context(&self) -> bool {
        self.context.is_some()
    }

    pub fn request_into(
        &mut self,
        input: &[u8],
        output: &mut [u8; MAXIMUM_BODY_CHAT_PROMPT_BYTES],
    ) -> Result<usize, BodyChatRefusal> {
        let (summary, digest) = self
            .context
            .as_ref()
            .ok_or(BodyChatRefusal::MalformedContext)?;
        let message = message_text(input)?;
        let mut history = [prompt_encoding::HistoryItem::EMPTY; MAXIMUM_BODY_CHAT_HISTORY_ITEMS];
        for (offset, slot) in history[..self.length].iter_mut().enumerate() {
            *slot = self.history[(self.oldest + offset) % self.history.len()].view();
        }
        let (_, length) =
            prompt_encoding::render(message, summary, digest, &history[..self.length], output)?;
        self.push(BodyChatRole::Human, message);
        Ok(length)
    }

    pub fn record_response(&mut self, input: &[u8]) -> Result<(), BodyChatRefusal> {
        if !self.has_context() {
            return Err(BodyChatRefusal::MalformedContext);
        }
        self.push(BodyChatRole::Body, message_text(input)?);
        Ok(())
    }

    fn push(&mut self, role: BodyChatRole, text: &str) {
        let capacity = self.history.len();
        let index = (self.oldest + self.length) % capacity;
        let slot = &mut self.history[index];
        slot.role = role;
        slot.bytes[..text.len()].copy_from_slice(text.as_bytes());
        slot.length = text.len();
        if self.length == capacity {
            self.oldest = (self.oldest + 1) % capacity;
        } else {
            self.length += 1;
        }
    }
}
