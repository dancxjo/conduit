use std::collections::VecDeque;

pub(in crate::installed_std) struct SingleCommitHost {
    committer: conduit_tongues::StreamingSpeechCommitter,
    queued: VecDeque<conduit_tongues::SpeakableSegment>,
    output: Vec<u8>,
}

impl SingleCommitHost {
    pub(super) fn new(identity: &str) -> Result<Self, String> {
        Ok(Self {
            committer: conduit_tongues::StreamingSpeechCommitter::new(identity)
                .map_err(|error| format!("prepare speech committer: {error:?}"))?,
            queued: VecDeque::with_capacity(conduit_tongues::MAXIMUM_COMMITTED_SEGMENTS),
            output: Vec::with_capacity(conduit_tongues::SPEECH_COMMIT_QUEUE_BYTES as usize),
        })
    }

    pub(super) fn execute(
        &mut self,
        contract: &str,
        input: &[u8],
    ) -> Result<Option<&[u8]>, String> {
        match contract {
            conduit_std_offers::GENERATED_SPEECH_PUSH_OPERATION => {
                let delta = std::str::from_utf8(input)
                    .map_err(|_| "generated speech delta is not UTF-8")?;
                self.queued.extend(
                    self.committer
                        .push(delta)
                        .map_err(|error| format!("commit generated speech: {error:?}"))?,
                );
            }
            conduit_std_offers::GENERATED_SPEECH_DRAIN_OPERATION => {}
            conduit_std_offers::GENERATED_SPEECH_CLOSE_OPERATION => {
                self.queued.extend(
                    self.committer
                        .close()
                        .map_err(|error| format!("close generated speech: {error:?}"))?,
                );
            }
            _ => return Err("unknown generated speech commit operation".into()),
        }
        self.output.clear();
        if let Some(segment) = self.queued.pop_front() {
            serde_json::to_writer(&mut self.output, &segment)
                .map_err(|error| format!("encode speakable segment: {error}"))?;
            Ok(Some(&self.output))
        } else {
            Ok(None)
        }
    }

    pub(super) fn cancel(&mut self) {
        self.committer.cancel();
        self.queued.clear();
        self.output.clear();
    }
}

pub(in crate::installed_std) enum GeneratedSpeechCommitHost {
    Single(SingleCommitHost),
    Replies(ReplyCommitHost),
}

impl GeneratedSpeechCommitHost {
    pub(super) fn new(identity: &str, replies: bool) -> Result<Self, String> {
        if replies {
            Ok(Self::Replies(ReplyCommitHost {
                committer: conduit_tongues::ReplySpeechCommitter::prepare(identity.into())
                    .map_err(|error| format!("prepare reply speech: {error:?}"))?,
                queued: VecDeque::with_capacity(conduit_tongues::MAXIMUM_COMMITTED_SEGMENTS + 1),
                output: Vec::with_capacity(conduit_tongues::MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES),
                deltas: 0,
                completions: 0,
                cancelled: false,
            }))
        } else {
            SingleCommitHost::new(identity).map(Self::Single)
        }
    }

    pub(in crate::installed_std) fn execute(
        &mut self,
        contract: &str,
        input: &[u8],
    ) -> Result<Option<&[u8]>, String> {
        match self {
            Self::Single(host) => host.execute(contract, input),
            Self::Replies(host) => host.execute(contract, input),
        }
    }

    pub(in crate::installed_std) fn cancel(&mut self) {
        match self {
            Self::Single(host) => host.cancel(),
            Self::Replies(host) => {
                host.cancelled = true;
                host.committer.cancel();
                host.queued.clear();
                host.output.clear();
            }
        }
    }
}

pub(in crate::installed_std) struct ReplyCommitHost {
    committer: conduit_tongues::ReplySpeechCommitter,
    queued: VecDeque<conduit_tongues::CommittedReplySpeech>,
    output: Vec<u8>,
    deltas: u64,
    completions: u32,
    cancelled: bool,
}

impl ReplyCommitHost {
    fn execute(&mut self, operation: &str, input: &[u8]) -> Result<Option<&[u8]>, String> {
        use conduit_ai::{view_generated_reply_event, GeneratedReplyEventView};
        if self.cancelled {
            return Err("reply speech commitment was cancelled".into());
        }
        match operation {
            conduit_std_offers::GENERATED_REPLY_SPEECH_PUSH_OPERATION => {
                if !self.queued.is_empty()
                    || self.completions >= conduit_tongues::MAXIMUM_SPEECH_REPLIES_PER_PLAY
                {
                    return Err("reply speech stream exhausted or still draining".into());
                }
                let event = view_generated_reply_event(input)
                    .map_err(|error| format!("decode generated reply: {error:?}"))?;
                let is_delta = matches!(event, GeneratedReplyEventView::Delta { .. });
                if is_delta && self.deltas >= conduit_ai::MAXIMUM_GENERATED_TEXT_CHUNKS {
                    return Err("reply speech stream exhausted its delta budget".into());
                }
                self.queued.extend(
                    self.committer
                        .accept_view(event)
                        .map_err(|error| format!("commit generated reply: {error:?}"))?,
                );
                self.deltas += u64::from(is_delta);
                self.completions += u32::from(!is_delta);
            }
            conduit_std_offers::GENERATED_REPLY_SPEECH_DRAIN_OPERATION => {}
            conduit_std_offers::GENERATED_REPLY_SPEECH_CLOSE_OPERATION => {
                if self.committer.has_open_reply() || !self.queued.is_empty() {
                    return Err("reply speech Flow closed before reply completion".into());
                }
            }
            _ => return Err("unknown reply speech operation".into()),
        }
        self.output.clear();
        let Some(event) = self.queued.pop_front() else {
            return Ok(None);
        };
        self.output.extend(
            event
                .encode()
                .map_err(|error| format!("encode reply speech: {error:?}"))?,
        );
        Ok(Some(&self.output))
    }
}
