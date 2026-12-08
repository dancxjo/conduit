//! Bounded Host Call adaptor for one complete reply at a time.
use conduit_tongues::{CommittedReplySpeech, ReplySpeechCommitter};
use std::collections::VecDeque;

pub(super) struct ReplyEventsHost {
    committer: ReplySpeechCommitter,
    queued: VecDeque<CommittedReplySpeech>,
    output: Vec<u8>,
    closed: bool,
}

impl ReplyEventsHost {
    pub(super) fn prepare(identity: &str) -> Result<Self, String> {
        Ok(Self {
            committer: ReplySpeechCommitter::prepare(identity.into())
                .map_err(|error| format!("prepare reply event committer: {error:?}"))?,
            queued: VecDeque::with_capacity(conduit_tongues::MAXIMUM_COMMITTED_SEGMENTS + 1),
            output: Vec::with_capacity(conduit_tongues::MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES),
            closed: false,
        })
    }

    pub(super) fn execute(
        &mut self,
        contract: &str,
        input: &[u8],
    ) -> Result<Option<&[u8]>, String> {
        if self.closed {
            return Err("reply event committer is closed".into());
        }
        match contract {
            conduit_std_offers::GENERATED_SPEECH_PUSH_OPERATION if self.queued.is_empty() => {
                let text = std::str::from_utf8(input).map_err(|_| "reply is not UTF-8")?;
                self.queued.extend(
                    self.committer
                        .accept_complete_text(text)
                        .map_err(|error| format!("commit reply events: {error:?}"))?,
                );
            }
            conduit_std_offers::GENERATED_SPEECH_DRAIN_OPERATION => {}
            conduit_std_offers::GENERATED_SPEECH_CLOSE_OPERATION if self.queued.is_empty() => {
                self.closed = true;
            }
            _ => return Err("reply event call does not match the current queue state".into()),
        }
        self.output.clear();
        let Some(event) = self.queued.pop_front() else {
            return Ok(None);
        };
        self.output.extend(
            event
                .encode()
                .map_err(|error| format!("encode committed reply event: {error:?}"))?,
        );
        Ok(Some(&self.output))
    }

    pub(super) fn cancel(&mut self) {
        self.queued.clear();
        self.output.clear();
        self.closed = true;
    }
}
