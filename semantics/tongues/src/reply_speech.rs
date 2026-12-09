//! Commit sequential generated replies with an explicit boundary even when no tail remains.

use crate::{
    decode_speakable_segment, encode_speakable_segment, SpeakableSegment, SpeechCommitRefusal,
    StreamingSpeechCommitter, MAXIMUM_ENCODED_SPEAKABLE_SEGMENT_BYTES,
};
use conduit_ai::GeneratedReplyEvent;

pub const SPEECH_COMMIT_STREAMING_REPLIES_KIND: &str = "speech/commit-streaming-replies";
pub const SPEECH_COMMIT_REPLY_EVENTS_KIND: &str = "speech/commit-reply-events";
pub const MAXIMUM_SPEECH_REPLIES_PER_PLAY: u32 = 32;
pub const SPEECH_SYNTHESIZE_REPLY_EVENTS_KIND: &str = "speech/synthesize-reply-events";

pub fn speech_commit_reply_events_contract() -> conduit_core::Kind {
    let mut kind = crate::speech_reply_commit_semantic_contract();
    kind.kind_id = conduit_core::kind_id(SPEECH_COMMIT_REPLY_EVENTS_KIND);
    kind.kind_contract_revision = "conduit.speech/commit-reply-events@1".into();
    kind.outputs[0].value_kind = conduit_core::kind_id(COMMITTED_REPLY_SPEECH_VALUE_KIND);
    kind.limits.max_queue_bytes = kind
        .limits
        .max_queue_bytes
        .max(MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES as u32);
    let location = conduit_core::FrontValueLocation::Output(kind.outputs[0].port_id.clone());
    add_reply_value_contract(&mut kind, location);
    kind
}

pub fn speech_commit_streaming_replies_contract() -> conduit_core::Kind {
    use conduit_core::{CheckedValueContract, FrontValueLocation, KindSemanticLaw::ValueContracts};
    let mut kind = speech_commit_reply_events_contract();
    kind.kind_id = conduit_core::kind_id(SPEECH_COMMIT_STREAMING_REPLIES_KIND);
    kind.kind_contract_revision = "conduit.speech/commit-streaming-replies@1".into();
    let input_kind = conduit_core::kind_id(conduit_ai::GENERATED_REPLY_EVENT_VALUE_KIND);
    let maximum = conduit_ai::MAXIMUM_GENERATED_REPLY_EVENT_BYTES as u32;
    kind.inputs[0].value_kind = input_kind.clone();
    kind.limits.max_queue_bytes = kind.limits.max_queue_bytes.max(maximum);
    let input = FrontValueLocation::Input(kind.inputs[0].port_id.clone());
    for law in &mut kind.semantic_laws {
        if let ValueContracts(contracts) = law {
            for value in contracts.iter_mut().filter(|value| value.location == input) {
                value.contract = CheckedValueContract::new(input_kind.clone(), maximum, vec![])
                    .expect("finite generated reply event");
            }
        }
    }
    kind
}

pub fn speech_synthesize_reply_events_contract() -> conduit_core::Kind {
    let mut kind = crate::streaming_synthesize_semantic_contract();
    kind.kind_id = conduit_core::kind_id(SPEECH_SYNTHESIZE_REPLY_EVENTS_KIND);
    kind.kind_contract_revision = "conduit.speech/synthesize-reply-events@2".into();
    kind.inputs[0].value_kind = conduit_core::kind_id(COMMITTED_REPLY_SPEECH_VALUE_KIND);
    kind.outputs[0].value_kind = conduit_core::kind_id(conduit_audio::PCM_REPLY_EVENT_VALUE_KIND);
    kind.startup_parameters
        .push(conduit_core::FrontStartupParameter {
            name: "maximum-replies".into(),
            value_type: conduit_core::kind_id("value/count"),
            has_default: true,
        });
    kind.configuration
        .push(conduit_core::KindConfigurationField {
            key: "maximum-replies".into(),
            default_value: conduit_core::ConfigurationValue::U64(4),
            rule: conduit_core::KindConfigurationRule::U64Range {
                minimum: 1,
                maximum: u64::from(MAXIMUM_SPEECH_REPLIES_PER_PLAY),
            },
        });
    let location = conduit_core::FrontValueLocation::Input(kind.inputs[0].port_id.clone());
    add_reply_value_contract(&mut kind, location);
    kind
}

fn add_reply_value_contract(
    kind: &mut conduit_core::Kind,
    location: conduit_core::FrontValueLocation,
) {
    use conduit_core::KindSemanticLaw::ValueContracts;
    let bound = conduit_core::FrontValueContract {
        location,
        contract: conduit_core::CheckedValueContract::new(
            conduit_core::kind_id(COMMITTED_REPLY_SPEECH_VALUE_KIND),
            MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES as u32,
            vec![],
        )
        .expect("finite committed reply event"),
    };
    if let Some(ValueContracts(contracts)) = kind
        .semantic_laws
        .iter_mut()
        .find(|law| matches!(law, ValueContracts(_)))
    {
        contracts.push(bound);
    } else {
        kind.semantic_laws.push(ValueContracts(vec![bound]));
    }
}

pub const COMMITTED_REPLY_SPEECH_VALUE_KIND: &str = "speech/committed-reply-event@1";
const MAGIC: &[u8; 8] = b"CDTSRP01";
const HEADER_BYTES: usize = 17;
pub const MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES: usize =
    HEADER_BYTES + MAXIMUM_ENCODED_SPEAKABLE_SEGMENT_BYTES;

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

impl CommittedReplySpeech {
    pub fn encode(&self) -> Result<Vec<u8>, ReplySpeechRefusal> {
        let (reply, tag, payload) = match self {
            Self::Segment { reply, segment } => (
                *reply,
                0,
                encode_speakable_segment(segment).map_err(ReplySpeechRefusal::Commit)?,
            ),
            Self::Completed { reply } => (*reply, 1, Vec::new()),
        };
        let mut bytes = Vec::with_capacity(HEADER_BYTES + payload.len());
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&reply.to_le_bytes());
        bytes.push(tag);
        bytes.extend_from_slice(&payload);
        Ok(bytes)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, ReplySpeechRefusal> {
        if !(HEADER_BYTES..=MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES).contains(&bytes.len())
            || bytes.get(..8) != Some(MAGIC)
        {
            return Err(ReplySpeechRefusal::Encoding);
        }
        let reply = u64::from_le_bytes(bytes[8..16].try_into().expect("checked reply header"));
        let payload = &bytes[HEADER_BYTES..];
        match bytes[16] {
            0 => Ok(Self::Segment {
                reply,
                segment: decode_speakable_segment(payload).map_err(ReplySpeechRefusal::Commit)?,
            }),
            1 if payload.is_empty() => Ok(Self::Completed { reply }),
            _ => Err(ReplySpeechRefusal::Encoding),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ReplySpeechRefusal {
    Sequence,
    Encoding,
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

    pub fn has_open_reply(&self) -> bool {
        self.next_chunk != 0
    }

    /// Commit one complete text value from a checked reply Flow.
    pub fn accept_complete_text(
        &mut self,
        text: &str,
    ) -> Result<Vec<CommittedReplySpeech>, ReplySpeechRefusal> {
        if self.next_chunk != 0 || text.len() > crate::MAXIMUM_PENDING_SPEECH_BYTES {
            return Err(ReplySpeechRefusal::Sequence);
        }
        let reply = self.reply;
        let next = reply.checked_add(1).ok_or(ReplySpeechRefusal::Sequence)?;
        let fresh = StreamingSpeechCommitter::new(self.stream_identity.clone())
            .map_err(ReplySpeechRefusal::Commit)?;
        let segments = self
            .committer
            .commit_reply(text)
            .map_err(ReplySpeechRefusal::Commit)?;
        let mut events = Vec::with_capacity(segments.len() + 1);
        events.extend(
            segments
                .into_iter()
                .map(|segment| CommittedReplySpeech::Segment { reply, segment }),
        );
        events.push(CommittedReplySpeech::Completed { reply });
        self.committer = fresh;
        self.reply = next;
        Ok(events)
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
    fn a_sentence_commits_while_its_reply_is_still_open() {
        let mut committer = ReplySpeechCommitter::prepare("speech/stream-proof".into()).unwrap();
        let first_sentence = "The creek is quiet.";
        let delta = |reply, sequence, text: &str| GeneratedReplyEvent::Delta {
            reply,
            chunk: GeneratedTextChunk::new(sequence, text.into()).unwrap(),
        };

        assert!(committer
            .accept(delta(0, 0, "The creek is"))
            .unwrap()
            .is_empty());
        let early = committer.accept(delta(0, 1, " quiet. The trail")).unwrap();
        let [CommittedReplySpeech::Segment { reply: 0, segment }] = early.as_slice() else {
            panic!("a complete sentence must be available before reply completion");
        };
        assert_eq!(segment.text.trim(), first_sentence);
        assert_eq!(segment.sequence, 0);

        let tail = committer
            .accept(GeneratedReplyEvent::Completed { reply: 0 })
            .unwrap();
        let [CommittedReplySpeech::Segment { reply: 0, segment }, CommittedReplySpeech::Completed { reply: 0 }] =
            tail.as_slice()
        else {
            panic!("completion must flush the tail and preserve the reply boundary");
        };
        assert_eq!(segment.text.trim(), "The trail");
        assert_eq!(segment.sequence, 1);

        let next = committer
            .accept(delta(1, 0, "The next turn begins. It"))
            .unwrap();
        let [CommittedReplySpeech::Segment { reply: 1, segment }] = next.as_slice() else {
            panic!("the next reply must also commit a sentence before completion");
        };
        assert_eq!(segment.sequence, 0);
    }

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
            for event in &output {
                assert_eq!(
                    &CommittedReplySpeech::decode(&event.encode().unwrap()).unwrap(),
                    event
                );
            }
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
    fn reply_boundary_has_an_exact_distinct_envelope() {
        let completion = CommittedReplySpeech::Completed { reply: 19 };
        let mut bytes = completion.encode().unwrap();
        assert_eq!(bytes.len(), HEADER_BYTES);
        assert_eq!(CommittedReplySpeech::decode(&bytes), Ok(completion));
        bytes.push(0);
        assert_eq!(
            CommittedReplySpeech::decode(&bytes),
            Err(ReplySpeechRefusal::Encoding)
        );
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
