//! Commit sequential generated replies with an explicit boundary even when no tail remains.

use crate::{SpeakableSegment, SpeechCommitRefusal, StreamingSpeechCommitter};
use conduit_ai::GeneratedReplyEvent;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommittedReplySpeech {
    Segment {
        reply: u64,
        segment: SpeakableSegment,
    },
    Completed {
        reply: u64,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum ReplySpeechRefusal {
    Sequence,
    Commit(SpeechCommitRefusal),
}

pub struct ReplySpeechCommitter {
    stream_identity: String,
    reply: u64,
    next_chunk: u64,
    committer: StreamingSpeechCommitter,
}

impl ReplySpeechCommitter {
    pub fn prepare(stream_identity: String) -> Result<Self, ReplySpeechRefusal> {
        let committer = StreamingSpeechCommitter::new(stream_identity.clone())
            .map_err(ReplySpeechRefusal::Commit)?;
        Ok(Self {
            stream_identity,
            reply: 0,
            next_chunk: 0,
            committer,
        })
    }

    pub fn accept(
        &mut self,
        event: GeneratedReplyEvent,
    ) -> Result<Vec<CommittedReplySpeech>, ReplySpeechRefusal> {
        let reply = self.reply;
        match event {
            GeneratedReplyEvent::Delta {
                reply: actual,
                chunk,
            } if actual == reply && *chunk.sequence() == self.next_chunk => {
                let next = self
                    .next_chunk
                    .checked_add(1)
                    .ok_or(ReplySpeechRefusal::Sequence)?;
                let segments = self
                    .committer
                    .push(chunk.text())
                    .map_err(ReplySpeechRefusal::Commit)?;
                self.next_chunk = next;
                Ok(segments
                    .into_iter()
                    .map(|segment| CommittedReplySpeech::Segment { reply, segment })
                    .collect())
            }
            GeneratedReplyEvent::Completed { reply: actual } if actual == reply => {
                let next = reply.checked_add(1).ok_or(ReplySpeechRefusal::Sequence)?;
                let fresh = StreamingSpeechCommitter::new(self.stream_identity.clone())
                    .map_err(ReplySpeechRefusal::Commit)?;
                let tail = self.committer.close().map_err(ReplySpeechRefusal::Commit)?;
                self.committer = fresh;
                self.reply = next;
                self.next_chunk = 0;
                Ok(tail
                    .into_iter()
                    .map(|segment| CommittedReplySpeech::Segment { reply, segment })
                    .chain(core::iter::once(CommittedReplySpeech::Completed { reply }))
                    .collect())
            }
            _ => Err(ReplySpeechRefusal::Sequence),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_ai::GeneratedTextChunk;

    #[test]
    fn separate_replies_cross_the_previous_segment_ceiling() {
        let mut committer = ReplySpeechCommitter::prepare("pete/voice".into()).unwrap();
        for reply in 0..40 {
            let delta = GeneratedReplyEvent::Delta {
                reply,
                chunk: GeneratedTextChunk::new(0, "Copper kite".into()).unwrap(),
            };
            let mut output = committer.accept(delta).unwrap();
            output.extend(
                committer
                    .accept(GeneratedReplyEvent::Completed { reply })
                    .unwrap(),
            );
            let [CommittedReplySpeech::Segment {
                reply: source,
                segment,
            }, CommittedReplySpeech::Completed { reply: terminal }] = output.as_slice()
            else {
                panic!("expected speech and an explicit reply boundary");
            };
            assert_eq!((*source, *terminal, segment.sequence), (reply, reply, 0));
        }
    }

    #[test]
    fn empty_reply_keeps_completion_and_out_of_order_input_does_not_advance() {
        let mut committer = ReplySpeechCommitter::prepare("pete/voice".into()).unwrap();
        assert_eq!(
            committer.accept(GeneratedReplyEvent::Completed { reply: 1 }),
            Err(ReplySpeechRefusal::Sequence)
        );
        assert_eq!(
            committer
                .accept(GeneratedReplyEvent::Completed { reply: 0 })
                .unwrap(),
            [CommittedReplySpeech::Completed { reply: 0 }]
        );
        assert_eq!(
            committer.accept(GeneratedReplyEvent::Completed { reply: 0 }),
            Err(ReplySpeechRefusal::Sequence)
        );
    }
}
