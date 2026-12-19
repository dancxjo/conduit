//! Bounded committed speech with explicit per-reply completion.

use crate::{
    decode_speakable_segment, encode_speakable_segment, SpeakableSegment, SpeechCommitRefusal,
    StreamingSpeechCommitter, MAXIMUM_ENCODED_SPEAKABLE_SEGMENT_BYTES,
};

use conduit_ai::{GeneratedReplyEvent, GeneratedReplyEventView};
use sha2::{Digest, Sha256};

pub const COMMITTED_REPLY_SPEECH_VALUE_KIND: &str = "speech/committed-reply-event@1";
pub const SPEECH_COMMIT_STREAMING_REPLIES_KIND: &str = "speech/commit-streaming-replies";

pub fn speech_commit_streaming_replies_contract() -> conduit_core::Kind {
    use conduit_core::{
        kind_id, CheckedValueContract, FrontValueContract, FrontValueLocation, KindSemanticLaw,
    };

    let mut kind = crate::speech_commit_contract().into_semantic_capability_contract();
    kind.kind_id = kind_id(SPEECH_COMMIT_STREAMING_REPLIES_KIND);
    kind.kind_contract_revision = "conduit.speech/commit-streaming-replies@1".into();
    kind.inputs[0].value_kind = kind_id(conduit_ai::GENERATED_REPLY_EVENT_VALUE_KIND);
    kind.outputs[0].value_kind = kind_id(COMMITTED_REPLY_SPEECH_VALUE_KIND);
    let ports = [
        (
            FrontValueLocation::Input(kind.inputs[0].port_id.clone()),
            kind.inputs[0].value_kind.clone(),
            conduit_ai::MAXIMUM_GENERATED_REPLY_EVENT_BYTES as u32,
        ),
        (
            FrontValueLocation::Output(kind.outputs[0].port_id.clone()),
            kind.outputs[0].value_kind.clone(),
            MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES as u32,
        ),
    ];
    kind.limits.max_queue_bytes = ports.iter().map(|(_, _, bytes)| bytes).copied().sum();
    kind.semantic_laws.push(KindSemanticLaw::ValueContracts(
        ports
            .into_iter()
            .map(|(location, value_kind, bytes)| FrontValueContract {
                location,
                contract: CheckedValueContract::new(value_kind, bytes, vec![])
                    .expect("finite reply commitment value"),
            })
            .collect(),
    ));
    kind
}

pub const REPLY_SEGMENT_KIND: &str = "speech/reply-segment";

/// Project the segment carried by a committed reply, preserving its canonical bytes.
pub fn reply_segment_contract() -> conduit_core::Kind {
    use conduit_core::{
        kind_id, port_id, CheckedValueContract, FrontValueContract, FrontValueLocation,
        KindSemanticLaw,
    };
    let mut kind = speech_commit_streaming_replies_contract();
    kind.kind_id = kind_id(REPLY_SEGMENT_KIND);
    kind.kind_contract_revision = "conduit.speech/reply-segment@1".into();
    kind.inputs[0].port_id = port_id("replies");
    kind.outputs[0].port_id = port_id("segment");
    kind.outputs[0].value_kind = kind_id(crate::SPEAKABLE_TEXT_VALUE_KIND);
    kind.limits.max_queue_bytes =
        (MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES + MAXIMUM_ENCODED_SPEAKABLE_SEGMENT_BYTES) as u32;
    kind.semantic_laws
        .retain(|law| !matches!(law, KindSemanticLaw::ValueContracts(_)));
    kind.semantic_laws
        .push(KindSemanticLaw::ValueContracts(vec![
            FrontValueContract {
                location: FrontValueLocation::Input(kind.inputs[0].port_id.clone()),
                contract: CheckedValueContract::new(
                    kind.inputs[0].value_kind.clone(),
                    MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES as u32,
                    vec![],
                )
                .expect("bounded committed reply event"),
            },
            FrontValueContract {
                location: FrontValueLocation::Output(kind.outputs[0].port_id.clone()),
                contract: CheckedValueContract::new(
                    kind.outputs[0].value_kind.clone(),
                    MAXIMUM_ENCODED_SPEAKABLE_SEGMENT_BYTES as u32,
                    vec![],
                )
                .expect("bounded reply segment"),
            },
        ]));
    kind
}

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
        let (reply, segment) = committed_reply_parts(bytes)?;
        match segment {
            Some(segment) => Ok(Self::Segment {
                reply,
                segment: decode_speakable_segment(segment).map_err(ReplySpeechRefusal::Commit)?,
            }),
            None => Ok(Self::Completed { reply }),
        }
    }
}

/// Check the reply framing and return the unchanged nested segment envelope.
/// The receiving segment Gear still validates its own envelope.
pub fn committed_reply_segment_bytes(bytes: &[u8]) -> Result<Option<&[u8]>, ReplySpeechRefusal> {
    committed_reply_parts(bytes).map(|(_, segment)| segment)
}

/// Borrow the nested segment and the exact enclosing reply ordinal.
pub fn committed_reply_parts(bytes: &[u8]) -> Result<(u64, Option<&[u8]>), ReplySpeechRefusal> {
    if !(HEADER_BYTES..=MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES).contains(&bytes.len())
        || bytes.get(..8) != Some(MAGIC)
    {
        return Err(ReplySpeechRefusal::Encoding);
    }
    let payload = &bytes[HEADER_BYTES..];
    let reply = u64::from_le_bytes(bytes[8..16].try_into().expect("checked reply header"));
    match bytes[16] {
        0 if !payload.is_empty() => Ok((reply, Some(payload))),
        1 if payload.is_empty() => Ok((reply, None)),
        _ => Err(ReplySpeechRefusal::Encoding),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ReplySpeechRefusal {
    Sequence,
    Encoding,
    Commit(SpeechCommitRefusal),
}

pub struct ReplySpeechCommitter {
    stream_identity: [u8; 32],
    reply: u64,
    next_chunk: u64,
    committer: StreamingSpeechCommitter,
}

impl ReplySpeechCommitter {
    pub fn prepare(stream_identity: String) -> Result<Self, ReplySpeechRefusal> {
        if stream_identity.is_empty() {
            return Err(ReplySpeechRefusal::Commit(
                SpeechCommitRefusal::EmptyStreamIdentity,
            ));
        }
        let stream_identity = Sha256::digest(stream_identity.as_bytes()).into();
        let committer = reply_committer(&stream_identity, 0)?;
        Ok(Self {
            stream_identity,
            reply: 0,
            next_chunk: 0,
            committer,
        })
    }

    pub fn cancel(&mut self) {
        self.committer.cancel();
    }

    pub fn has_open_reply(&self) -> bool {
        self.next_chunk != 0
    }

    pub fn accept(
        &mut self,
        event: GeneratedReplyEvent,
    ) -> Result<Vec<CommittedReplySpeech>, ReplySpeechRefusal> {
        self.accept_view((&event).into())
    }

    /// Commit a validated event borrowed from the admitted input value.
    pub fn accept_view(
        &mut self,
        event: GeneratedReplyEventView<'_>,
    ) -> Result<Vec<CommittedReplySpeech>, ReplySpeechRefusal> {
        let reply = self.reply;
        match event {
            GeneratedReplyEventView::Delta {
                reply: actual,
                sequence,
                text,
            } if actual == reply && sequence == self.next_chunk => {
                let next = self
                    .next_chunk
                    .checked_add(1)
                    .ok_or(ReplySpeechRefusal::Sequence)?;
                let segments = self
                    .committer
                    .push(text)
                    .map_err(ReplySpeechRefusal::Commit)?;
                self.next_chunk = next;
                Ok(segments
                    .into_iter()
                    .map(|segment| CommittedReplySpeech::Segment { reply, segment })
                    .collect())
            }
            GeneratedReplyEventView::Completed { reply: actual } if actual == reply => {
                let next = reply.checked_add(1).ok_or(ReplySpeechRefusal::Sequence)?;
                let fresh = reply_committer(&self.stream_identity, next)?;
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

/// A bounded identity for each reply. Its segment ordinals restart at zero.
fn reply_committer(
    stream_identity: &[u8; 32],
    reply: u64,
) -> Result<StreamingSpeechCommitter, ReplySpeechRefusal> {
    let mut digest = Sha256::new();
    digest.update(b"conduit.speech/reply-stream@1");
    digest.update(stream_identity);
    digest.update(reply.to_le_bytes());
    StreamingSpeechCommitter::new(format!("reply/{:x}", digest.finalize()))
        .map_err(ReplySpeechRefusal::Commit)
}

pub const REPLY_SPEECH_STREAM_IDENTITY_BYTES: usize = "reply/".len() + 64;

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
        let encoded = early[0].encode().unwrap();
        assert_eq!(
            committed_reply_segment_bytes(&encoded).unwrap(),
            Some(encode_speakable_segment(segment).unwrap().as_slice())
        );
        assert_eq!(segment.text.trim(), first_sentence);
        assert_eq!(segment.sequence, 0);
        let original_stream = segment.stream_identity.as_str();
        assert_eq!(original_stream.len(), REPLY_SPEECH_STREAM_IDENTITY_BYTES);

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
        assert_eq!(segment.stream_identity, original_stream);

        let next = committer
            .accept(delta(1, 0, "The next turn begins. It"))
            .unwrap();
        let [CommittedReplySpeech::Segment { reply: 1, segment }] = next.as_slice() else {
            panic!("the next reply must also commit a sentence before completion");
        };
        assert_eq!(segment.sequence, 0);
        assert_ne!(segment.stream_identity, original_stream);
    }

    #[test]
    fn completion_requires_an_exact_header_and_retains_reply_identity() {
        let event = CommittedReplySpeech::Completed { reply: 12 };
        let mut bytes = event.encode().unwrap();
        assert_eq!(committed_reply_segment_bytes(&bytes), Ok(None));
        assert_eq!(CommittedReplySpeech::decode(&bytes), Ok(event));
        bytes.push(0);
        assert_eq!(
            CommittedReplySpeech::decode(&bytes),
            Err(ReplySpeechRefusal::Encoding)
        );
    }
}
