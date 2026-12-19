//! Per-Back storage and numbering for a continuing generated-reply Flow.

pub(super) struct ReplyOutput {
    reply: u64,
    bytes: Box<[u8]>,
    length: usize,
}

impl ReplyOutput {
    pub(super) const BACKING_BYTES: usize = conduit_ai::MAXIMUM_GENERATED_REPLY_EVENT_BYTES;

    pub(super) fn prepare() -> Self {
        Self {
            reply: 0,
            bytes: vec![0; Self::BACKING_BYTES].into_boxed_slice(),
            length: 0,
        }
    }

    pub(super) fn can_start(&self) -> bool {
        self.reply < conduit_ai::MAXIMUM_GENERATED_REPLIES_PER_PLAY
    }

    pub(super) fn stage(
        &mut self,
        chunk: Option<&[u8]>,
    ) -> Result<u32, conduit_ai::GeneratedTextFlowRefusal> {
        self.length =
            conduit_ai::encode_generated_reply_event_into(self.reply, chunk, &mut self.bytes)?;
        Ok(self.length as u32)
    }

    pub(super) fn next_reply(&mut self) -> Option<()> {
        self.reply = self.reply.checked_add(1)?;
        Some(())
    }

    pub(super) fn bytes(&self) -> Option<&[u8]> {
        (self.length != 0).then_some(&self.bytes[..self.length])
    }

    pub(super) fn clear(&mut self) {
        self.length = 0;
    }
}
