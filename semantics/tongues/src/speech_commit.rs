//! Conduit envelope for Tongues' irreversible generated-speech boundary.
//!
//! Tongues owns streaming text segmentation. Conduit adds only the portable
//! Front, bounded segment envelope, and content-private execution evidence.

use conduit_core::{
    kind_id, port_id, CapabilityLimits, KindIdentity, PortDescriptor, PortDirection, PortTemporal,
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};
use std::{string::String, vec, vec::Vec};

use crate::{SpeakableSegment, SpeechCommitReason, SpeechCommitRefusal, SpeechRecognitionContract};

pub const SPEECH_COMMIT_KIND: &str = "speech/commit-generated-text";
pub const SPEECH_REPLY_COMMIT_KIND: &str = "speech/commit-generated-replies";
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
        if self.closed {
            return Err(SpeechCommitRefusal::AlreadyClosed);
        }
        if delta.is_empty() {
            return Err(SpeechCommitRefusal::EmptyDelta);
        }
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

    /// Conservative sum of allocation requests for one complete reply on the
    /// pinned Tongues segmenter. It includes the text that stays queued.
    pub fn complete_reply_backing_bytes(identity_bytes: usize) -> Option<usize> {
        let width = MAXIMUM_PENDING_SPEECH_BYTES;
        let segments = MAXIMUM_COMMITTED_SEGMENTS;
        // Each boundary consumes at least one input byte. With n bytes
        // pending, lowercase prefix copies total at most 1 + ... + n.
        let prefix_bytes = (1..=width).map(|n| n * (n + 1) / 2).sum::<usize>();
        // Tongues collects char_indices into one doubling Vec per boundary,
        // and split_off allocates at most the pending byte count.
        let scan_bytes =
            (1..=width).sum::<usize>() * (4 * core::mem::size_of::<(usize, char)>() + 1);
        // The segmenter may temporarily stage a segment per input byte before
        // the committer checks its smaller output limit.
        let text_headers = (4 * width + 1) * core::mem::size_of::<String>();
        let envelopes = segments
            .checked_mul(core::mem::size_of::<SpeakableSegment>().checked_add(identity_bytes)?)?;
        (prefix_bytes + scan_bytes + text_headers + width).checked_add(envelopes)
    }

    /// Commit one complete reply atomically across the boundary and final flush.
    pub fn commit_reply(
        &mut self,
        reply: &str,
    ) -> Result<Vec<SpeakableSegment>, SpeechCommitRefusal> {
        if self.closed {
            return Err(SpeechCommitRefusal::AlreadyClosed);
        }
        if reply.is_empty() {
            return Err(SpeechCommitRefusal::EmptyDelta);
        }
        if reply.len() > MAXIMUM_PENDING_SPEECH_BYTES || !self.segmenter.pending_text().is_empty() {
            return Err(SpeechCommitRefusal::PendingBoundExceeded);
        }
        let mut segmenter = speaking::StreamingSegmenter::default();
        let boundary = segmenter.push(reply);
        let tail = segmenter.finish();
        self.validate_segments(boundary.iter().chain(&tail))?;
        let mut output = Vec::with_capacity(boundary.len() + tail.len());
        self.append_segments(boundary, SpeechCommitReason::TonguesBoundary, &mut output);
        self.append_segments(tail, SpeechCommitReason::FinalFlush, &mut output);
        Ok(output)
    }

    pub fn close(&mut self) -> Result<Vec<SpeakableSegment>, SpeechCommitRefusal> {
        let committed = self.finish_turn();
        self.closed = true;
        committed
    }

    /// Flush a complete reply while retaining the shared playback sequence,
    /// digest, and segment budget for subsequent replies.
    pub fn finish_turn(&mut self) -> Result<Vec<SpeakableSegment>, SpeechCommitRefusal> {
        if self.closed {
            return Err(SpeechCommitRefusal::AlreadyClosed);
        }
        let segments = self.segmenter.finish();
        self.segmenter = speaking::StreamingSegmenter::default();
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
        self.validate_segments(segments.iter())?;
        let mut output = Vec::with_capacity(segments.len());
        self.append_segments(segments, reason, &mut output);
        Ok(output)
    }

    fn validate_segments<'a>(
        &self,
        segments: impl Iterator<Item = &'a String>,
    ) -> Result<(), SpeechCommitRefusal> {
        let mut remaining = MAXIMUM_COMMITTED_SEGMENTS - self.committed_segments;
        for text in segments {
            if text.is_empty() || text.len() > MAXIMUM_SPEAKABLE_SEGMENT_BYTES {
                return Err(SpeechCommitRefusal::SegmentBoundExceeded);
            }
            remaining = remaining
                .checked_sub(1)
                .ok_or(SpeechCommitRefusal::SegmentQueueFull)?;
        }
        Ok(())
    }

    fn append_segments(
        &mut self,
        segments: Vec<String>,
        reason: SpeechCommitReason,
        output: &mut Vec<SpeakableSegment>,
    ) {
        for text in segments {
            self.committed_hasher.update(text.as_bytes());
            self.committed_text_bytes += text.len();
            output.push(SpeakableSegment {
                stream_identity: self.stream_identity.clone(),
                sequence: self.sequence,
                text,
                reason,
            });
            self.sequence = self.sequence.saturating_add(1);
            self.committed_segments += 1;
        }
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

/// Each input value is one complete model reply, so its last phrase can be
/// committed without waiting for the conversation Flow to close.
pub fn speech_reply_commit_semantic_contract() -> conduit_core::Kind {
    let mut kind = speech_commit_semantic_contract();
    kind.kind_id = kind_id(SPEECH_REPLY_COMMIT_KIND);
    kind.kind_contract_revision = KindIdentity::from("conduit.speech/commit-generated-replies@1");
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
    fn complete_reply_over_segment_budget_leaves_evidence_and_sequence_unchanged() {
        let mut committer = StreamingSpeechCommitter::new("reply/proof").unwrap();
        for _ in 0..MAXIMUM_COMMITTED_SEGMENTS - 1 {
            assert_eq!(committer.commit_reply("Ready.").unwrap().len(), 1);
        }
        let before = committer.evidence(None, None, 0);
        assert_eq!(
            committer.commit_reply("Ready. Final words"),
            Err(SpeechCommitRefusal::SegmentQueueFull),
        );
        assert_eq!(committer.evidence(None, None, 0), before);
        let last = committer.commit_reply("Final words").unwrap();
        assert_eq!(last[0].sequence, (MAXIMUM_COMMITTED_SEGMENTS - 1) as u32);
        assert_eq!(last[0].reason, SpeechCommitReason::FinalFlush);
    }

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
