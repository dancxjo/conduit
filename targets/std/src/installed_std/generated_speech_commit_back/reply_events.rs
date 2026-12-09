//! Bounded Host Calls that preserve committed segment and reply boundaries.
use conduit_tongues::{CommittedReplySpeech, ReplySpeechCommitter};
use std::collections::VecDeque;

pub(super) struct ReplyEventsHost {
    committer: ReplySpeechCommitter,
    queued: VecDeque<CommittedReplySpeech>,
    output: Vec<u8>,
    closed: bool,
    streaming_input: bool,
}

impl ReplyEventsHost {
    pub(super) fn prepare(identity: &str, streaming_input: bool) -> Result<Self, String> {
        Ok(Self {
            committer: ReplySpeechCommitter::prepare(identity.into())
                .map_err(|error| format!("prepare reply event committer: {error:?}"))?,
            queued: VecDeque::with_capacity(conduit_tongues::MAXIMUM_COMMITTED_SEGMENTS + 1),
            output: Vec::with_capacity(conduit_tongues::MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES),
            closed: false,
            streaming_input,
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
                let events = if self.streaming_input {
                    let event = conduit_ai::GeneratedReplyEvent::decode(input)
                        .map_err(|error| format!("decode generated reply event: {error:?}"))?;
                    self.committer.accept(event)
                } else {
                    let text = std::str::from_utf8(input).map_err(|_| "reply is not UTF-8")?;
                    self.committer.accept_complete_text(text)
                };
                self.queued
                    .extend(events.map_err(|error| format!("commit reply events: {error:?}"))?);
            }
            conduit_std_offers::GENERATED_SPEECH_DRAIN_OPERATION => {}
            conduit_std_offers::GENERATED_SPEECH_CLOSE_OPERATION if self.queued.is_empty() => {
                if self.committer.has_open_reply() {
                    return Err("generated Flow closed before the reply completed".into());
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_ai::{GeneratedReplyEvent, GeneratedTextChunk};
    use conduit_std_offers::{
        GENERATED_SPEECH_CLOSE_OPERATION, GENERATED_SPEECH_DRAIN_OPERATION,
        GENERATED_SPEECH_PUSH_OPERATION,
    };

    #[test]
    fn streaming_replies_commit_sentences_early_and_preserve_each_completion() {
        let mut host = ReplyEventsHost::prepare("speech/ordered", true).unwrap();
        for reply in 0..2 {
            let delta = GeneratedReplyEvent::Delta {
                reply,
                chunk: GeneratedTextChunk::new(0, "The creek is quiet. The trail".into()).unwrap(),
            };
            let encoded = delta.encode().unwrap();
            let first = host
                .execute(GENERATED_SPEECH_PUSH_OPERATION, &encoded)
                .unwrap()
                .unwrap();
            assert!(matches!(
                CommittedReplySpeech::decode(first).unwrap(),
                CommittedReplySpeech::Segment { reply: active, segment }
                    if active == reply && segment.text.trim() == "The creek is quiet."
            ));
            assert!(host.execute(GENERATED_SPEECH_CLOSE_OPERATION, &[]).is_err());
            let done = GeneratedReplyEvent::Completed { reply }.encode().unwrap();
            let tail = host
                .execute(GENERATED_SPEECH_PUSH_OPERATION, &done)
                .unwrap()
                .unwrap();
            assert!(matches!(
                CommittedReplySpeech::decode(tail).unwrap(),
                CommittedReplySpeech::Segment { reply: active, segment }
                    if active == reply && segment.text.trim() == "The trail"
            ));
            let marker = host
                .execute(GENERATED_SPEECH_DRAIN_OPERATION, &done)
                .unwrap()
                .unwrap();
            assert_eq!(
                CommittedReplySpeech::decode(marker).unwrap(),
                CommittedReplySpeech::Completed { reply }
            );
        }
        assert!(host
            .execute(GENERATED_SPEECH_CLOSE_OPERATION, &[])
            .unwrap()
            .is_none());
    }
}
