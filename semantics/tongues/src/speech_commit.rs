//! Conduit envelope for Tongues' irreversible generated-speech boundary.
//!
//! Tongues owns streaming text segmentation. Conduit adds only the portable
//! Front, bounded segment envelope, and content-private execution evidence.

use conduit_core::{
    kind_id, port_id, CapabilityLimits, KindIdentity, PortDescriptor, PortDirection, PortTemporal,
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};
use std::{io, string::String, vec, vec::Vec};

use crate::{SpeakableSegment, SpeechCommitReason, SpeechCommitRefusal, SpeechRecognitionContract};

pub const SPEECH_COMMIT_KIND: &str = "speech/commit-generated-text";
pub const SPEECH_COMMIT_REVISION: &str = "conduit.speech/commit-generated-text@2";
pub const SPEAKABLE_TEXT_VALUE_KIND: &str = "speech/speakable-text@1";
pub const MAXIMUM_PENDING_SPEECH_BYTES: usize = 1_024;
pub const MAXIMUM_SPEAKABLE_SEGMENT_BYTES: usize = 1_024;
pub const MAXIMUM_ENCODED_SPEAKABLE_SEGMENT_BYTES: usize = 2_048;
pub const MAXIMUM_COMMITTED_SEGMENTS: usize = 32;
pub const SPEECH_COMMIT_QUEUE_BYTES: u32 = 32 * 1024;

// The semantic type owns the meaning; this adapter preserves the established
// JSON representation used at the Tongues boundary.
impl Serialize for SpeechCommitReason {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(match self {
            Self::TonguesBoundary => "tongues-boundary",
            Self::FinalFlush => "final-flush",
        })
    }
}

impl<'de> Deserialize<'de> for SpeechCommitReason {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        match String::deserialize(deserializer)?.as_str() {
            "tongues-boundary" => Ok(Self::TonguesBoundary),
            "final-flush" => Ok(Self::FinalFlush),
            _ => Err(serde::de::Error::custom("unknown speech commit reason")),
        }
    }
}

pub fn encode_speakable_segment(
    segment: &SpeakableSegment,
) -> Result<Vec<u8>, SpeechCommitRefusal> {
    if segment.stream_identity.is_empty()
        || segment.text.is_empty()
        || segment.text.len() > MAXIMUM_SPEAKABLE_SEGMENT_BYTES
    {
        return Err(SpeechCommitRefusal::SegmentBoundExceeded);
    }
    let encoded =
        serde_json::to_vec(segment).map_err(|_| SpeechCommitRefusal::SegmentBoundExceeded)?;
    if encoded.len() > MAXIMUM_ENCODED_SPEAKABLE_SEGMENT_BYTES {
        return Err(SpeechCommitRefusal::SegmentBoundExceeded);
    }
    Ok(encoded)
}

pub fn decode_speakable_segment(encoded: &[u8]) -> Result<SpeakableSegment, SpeechCommitRefusal> {
    if encoded.len() > MAXIMUM_ENCODED_SPEAKABLE_SEGMENT_BYTES {
        return Err(SpeechCommitRefusal::SegmentBoundExceeded);
    }
    let segment: SpeakableSegment =
        serde_json::from_slice(encoded).map_err(|_| SpeechCommitRefusal::SegmentBoundExceeded)?;
    if encode_speakable_segment(&segment)? != encoded {
        return Err(SpeechCommitRefusal::SegmentBoundExceeded);
    }
    Ok(segment)
}

/// Measure the canonical envelope without retaining a second copy of its bytes.
struct SegmentByteBudget(usize);

impl io::Write for SegmentByteBudget {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 = self
            .0
            .checked_sub(bytes.len())
            .ok_or(io::ErrorKind::WriteZero)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SpeechCommitEvidence {
    pub stream_identity: String,
    pub segment_count: u16,
    pub committed_text_bytes: u32,
    pub committed_text_sha256: [u8; 32],
    pub first_audio_latency_milliseconds: Option<u32>,
    pub maximum_inter_segment_gap_milliseconds: Option<u32>,
    pub pcm_extent_bytes: u64,
    pub cancelled: bool,
}

#[derive(Clone, Debug)]
pub struct StreamingSpeechCommitter {
    stream_identity: String,
    segmenter: speaking::StreamingSegmenter,
    sequence: u32,
    committed_segments: usize,
    committed_text_bytes: usize,
    committed_hasher: Sha256,
    closed: bool,
    cancelled: bool,
}

impl StreamingSpeechCommitter {
    pub fn new(stream_identity: impl Into<String>) -> Result<Self, SpeechCommitRefusal> {
        let stream_identity = stream_identity.into();
        if stream_identity.is_empty() {
            return Err(SpeechCommitRefusal::EmptyStreamIdentity);
        }
        Ok(Self {
            stream_identity,
            segmenter: speaking::StreamingSegmenter::default(),
            sequence: 0,
            committed_segments: 0,
            committed_text_bytes: 0,
            committed_hasher: Sha256::new(),
            closed: false,
            cancelled: false,
        })
    }

    pub fn push(&mut self, delta: &str) -> Result<Vec<SpeakableSegment>, SpeechCommitRefusal> {
        self.check_delta(delta)?;
        if self
            .segmenter
            .pending_text()
            .len()
            .saturating_add(delta.len())
            > MAXIMUM_PENDING_SPEECH_BYTES
        {
            return Err(SpeechCommitRefusal::PendingBoundExceeded);
        }
        let segments = self.segmenter.push(delta);
        self.wrap(segments, SpeechCommitReason::TonguesBoundary)
    }

    /// A selected model may supply several complete clauses in one chunk.
    /// Only the uncommitted remainder must fit the pending-text envelope.
    pub fn push_generated_chunk(
        &mut self,
        delta: &str,
    ) -> Result<Vec<SpeakableSegment>, SpeechCommitRefusal> {
        self.check_delta(delta)?;
        if delta.len() > conduit_ai::MAXIMUM_GENERATED_TEXT_CHUNK_BYTES {
            return Err(SpeechCommitRefusal::PendingBoundExceeded);
        }
        // The temporary work is bounded by one checked model chunk plus the
        // previous pending extent. Publish no prefix if the remainder refuses.
        let segments = self.segmenter.push(delta);
        if self.segmenter.pending_text().len() > MAXIMUM_PENDING_SPEECH_BYTES {
            self.segmenter.cancel();
            self.closed = true;
            return Err(SpeechCommitRefusal::PendingBoundExceeded);
        }
        self.wrap(segments, SpeechCommitReason::TonguesBoundary)
    }

    fn check_delta(&self, delta: &str) -> Result<(), SpeechCommitRefusal> {
        if self.closed {
            return Err(SpeechCommitRefusal::AlreadyClosed);
        }
        if delta.is_empty() {
            return Err(SpeechCommitRefusal::EmptyDelta);
        }
        Ok(())
    }

    pub fn close(&mut self) -> Result<Vec<SpeakableSegment>, SpeechCommitRefusal> {
        if self.closed {
            return Err(SpeechCommitRefusal::AlreadyClosed);
        }
        let segments = self.segmenter.finish();
        self.closed = true;
        self.wrap(segments, SpeechCommitReason::FinalFlush)
    }

    pub fn cancel(&mut self) {
        self.segmenter.cancel();
        self.closed = true;
        self.cancelled = true;
    }

    pub fn pending_text(&self) -> &str {
        self.segmenter.pending_text()
    }

    pub fn evidence(
        &self,
        first_audio_latency_milliseconds: Option<u32>,
        maximum_inter_segment_gap_milliseconds: Option<u32>,
        pcm_extent_bytes: u64,
    ) -> SpeechCommitEvidence {
        SpeechCommitEvidence {
            stream_identity: self.stream_identity.clone(),
            segment_count: self.committed_segments as u16,
            committed_text_bytes: self.committed_text_bytes as u32,
            committed_text_sha256: self.committed_hasher.clone().finalize().into(),
            first_audio_latency_milliseconds,
            maximum_inter_segment_gap_milliseconds,
            pcm_extent_bytes,
            cancelled: self.cancelled,
        }
    }

    fn wrap(
        &mut self,
        segments: Vec<String>,
        reason: SpeechCommitReason,
    ) -> Result<Vec<SpeakableSegment>, SpeechCommitRefusal> {
        // The caller receives all of a segment batch or none of it.
        // Segmenting already consumed the input delta, so a refused batch
        // ends this stream without claiming that any of its words committed.
        let refusal = if segments
            .iter()
            .any(|text| text.is_empty() || text.len() > MAXIMUM_SPEAKABLE_SEGMENT_BYTES)
        {
            Some(SpeechCommitRefusal::SegmentBoundExceeded)
        } else if segments.len() > MAXIMUM_COMMITTED_SEGMENTS - self.committed_segments {
            Some(SpeechCommitRefusal::SegmentQueueFull)
        } else {
            None
        };
        if let Some(refusal) = refusal {
            self.segmenter.cancel();
            self.closed = true;
            return Err(refusal);
        }
        let mut output = Vec::with_capacity(segments.len());
        for (offset, text) in segments.into_iter().enumerate() {
            let segment = SpeakableSegment {
                stream_identity: self.stream_identity.clone(),
                sequence: self.sequence.saturating_add(offset as u32),
                text,
                reason,
            };
            if serde_json::to_writer(
                SegmentByteBudget(MAXIMUM_ENCODED_SPEAKABLE_SEGMENT_BYTES),
                &segment,
            )
            .is_err()
            {
                self.segmenter.cancel();
                self.closed = true;
                return Err(SpeechCommitRefusal::SegmentBoundExceeded);
            }
            output.push(segment);
        }
        for segment in &output {
            self.committed_hasher.update(segment.text.as_bytes());
            self.committed_text_bytes += segment.text.len();
        }
        self.sequence = self.sequence.saturating_add(output.len() as u32);
        self.committed_segments += output.len();
        Ok(output)
    }
}

pub fn speech_commit_contract() -> SpeechRecognitionContract {
    SpeechRecognitionContract {
        kind_id: kind_id(SPEECH_COMMIT_KIND),
        kind_contract_revision: KindIdentity::from(SPEECH_COMMIT_REVISION),
        inputs: vec![flow_port(
            "generated",
            conduit_text::TEXT_VALUE_KIND,
            PortDirection::Input,
        )],
        outputs: vec![flow_port(
            "segments",
            SPEAKABLE_TEXT_VALUE_KIND,
            PortDirection::Output,
        )],
        limits: CapabilityLimits {
            max_active_instances: 1,
            max_queue_items: MAXIMUM_COMMITTED_SEGMENTS as u16,
            max_queue_bytes: SPEECH_COMMIT_QUEUE_BYTES,
        },
    }
}

/// The closing generated-text Flow has an explicit finite envelope. The
/// unchanged Tongues pending-text budget applies across deltas before commit.
pub fn speech_commit_semantic_contract() -> conduit_core::Kind {
    let mut kind = speech_commit_contract().into_semantic_capability_contract();
    kind.semantic_laws
        .push(conduit_core::KindSemanticLaw::ValueContracts(vec![
            conduit_core::FrontValueContract {
                location: conduit_core::FrontValueLocation::Input(port_id("generated")),
                contract: conduit_core::CheckedValueContract::new(
                    kind_id(conduit_text::TEXT_VALUE_KIND),
                    MAXIMUM_PENDING_SPEECH_BYTES as u32,
                    vec![],
                )
                .expect("finite speech commitment text"),
            },
        ]));
    kind
}

fn flow_port(name: &str, value_kind: &str, direction: PortDirection) -> PortDescriptor {
    PortDescriptor {
        port_id: port_id(name),
        value_kind: kind_id(value_kind),
        direction,
        temporal: PortTemporal::Flow { closes: true },
        abnormal_kind: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conduit_envelopes_exact_tongues_boundaries_without_resegmenting() {
        let input =
            "First phrase, with enough material to commit safely after the clause; second ends.";
        let mut tongues = speaking::StreamingSegmenter::default();
        let mut expected = Vec::new();
        for delta in input.as_bytes().chunks(7) {
            expected.extend(tongues.push(std::str::from_utf8(delta).unwrap()));
        }
        expected.extend(tongues.finish());

        let mut conduit = StreamingSpeechCommitter::new("answer/test").unwrap();
        let mut actual = Vec::new();
        for delta in input.as_bytes().chunks(7) {
            actual.extend(
                conduit
                    .push(std::str::from_utf8(delta).unwrap())
                    .unwrap()
                    .into_iter()
                    .map(|segment| segment.text),
            );
        }
        actual.extend(
            conduit
                .close()
                .unwrap()
                .into_iter()
                .map(|segment| segment.text),
        );
        assert_eq!(actual, expected);
        assert_eq!(actual.concat(), input);
    }

    #[test]
    fn generated_chunk_may_cross_the_pending_bound_when_clauses_commit() {
        let sentence = "The Body can listen while the clock stays on the shared Face. ";
        let text = sentence.repeat(18);
        assert!(text.len() > MAXIMUM_PENDING_SPEECH_BYTES);
        let mut commit = StreamingSpeechCommitter::new("answer/stream").unwrap();
        let segments = commit.push_generated_chunk(&text).unwrap();
        assert_eq!(segments.len(), 18);
        assert_eq!(
            segments
                .iter()
                .map(|segment| segment.text.as_str())
                .collect::<String>(),
            text
        );
        assert!(commit.pending_text().is_empty());
    }

    #[test]
    fn generated_chunk_with_an_overlong_tail_commits_no_prefix() {
        let text = format!(
            "First sentence. {}",
            "x".repeat(MAXIMUM_PENDING_SPEECH_BYTES + 1)
        );
        let mut commit = StreamingSpeechCommitter::new("answer/stream").unwrap();
        assert_eq!(
            commit.push_generated_chunk(&text),
            Err(SpeechCommitRefusal::PendingBoundExceeded)
        );
        assert_eq!(commit.evidence(None, None, 0).segment_count, 0);
        assert_eq!(commit.close(), Err(SpeechCommitRefusal::AlreadyClosed));
    }

    #[test]
    fn an_over_capacity_batch_does_not_commit_an_unreturned_prefix() {
        let mut commit = StreamingSpeechCommitter::new("answer/pressure").unwrap();
        let admitted = vec!["Previous sentence. ".into(); MAXIMUM_COMMITTED_SEGMENTS - 1];
        commit
            .wrap(admitted, SpeechCommitReason::TonguesBoundary)
            .unwrap();
        let prior = commit.evidence(None, None, 0);
        let batch = vec![
            "First unreturned sentence. ".into(),
            "Second unreturned sentence.".into(),
        ];
        assert_eq!(
            commit.wrap(batch, SpeechCommitReason::TonguesBoundary),
            Err(SpeechCommitRefusal::SegmentQueueFull)
        );
        assert_eq!(commit.evidence(None, None, 0), prior);
        assert_eq!(
            commit.push("Must not resume."),
            Err(SpeechCommitRefusal::AlreadyClosed)
        );
    }

    #[test]
    fn json_expansion_cannot_commit_an_undeliverable_speech_batch() {
        let mut commit = StreamingSpeechCommitter::new("answer/encoded-bound").unwrap();
        let prior = commit.evidence(None, None, 0);
        let escaped = "\0".repeat(400);
        assert!(escaped.len() < MAXIMUM_SPEAKABLE_SEGMENT_BYTES);
        assert_eq!(
            commit.wrap(
                vec!["This prefix fits.".into(), escaped],
                SpeechCommitReason::TonguesBoundary,
            ),
            Err(SpeechCommitRefusal::SegmentBoundExceeded)
        );
        assert_eq!(commit.evidence(None, None, 0), prior);
        assert_eq!(commit.close(), Err(SpeechCommitRefusal::AlreadyClosed));
    }

    #[test]
    fn cancellation_delegates_pending_text_release_to_tongues() {
        let mut commit = StreamingSpeechCommitter::new("answer/cancel").unwrap();
        assert!(commit.push("not stable yet").unwrap().is_empty());
        assert!(!commit.pending_text().is_empty());
        commit.cancel();
        assert!(commit.pending_text().is_empty());
        assert!(commit.push("must not resume").is_err());
        assert!(commit.evidence(None, None, 0).cancelled);
    }
}
