//! Fixed-cardinality content for one independently admitted snapshot generation.
//! This does not issue a grant, execute storage or infer durable completion.
use super::*;
use conduit_core::{BoundedResourceRef, ResourceReferenceRefusal};

/// A fixed digest of every canonical field of the selected immutable reference.
/// Both peers must independently select the reference; this digest grants no
/// storage authority and does not establish that the generation was committed.
pub fn recording_reference_scope(
    reference: &BoundedResourceRef,
) -> Result<[u8; 32], ResourceReferenceRefusal> {
    Ok(reference_scope_bytes(&reference.encode()?))
}

fn reference_scope_bytes(encoded: &[u8]) -> [u8; 32] {
    conduit_core::semantic_digest("conduit.environment/recording-reference-scope@1", encoded)
}

#[derive(Debug, PartialEq, Eq)]
pub enum RecordingSnapshotRefusal {
    Absent,
    Samples,
    Extent,
    Reference(ResourceReferenceRefusal),
    Incomplete,
    RetainedReference,
    RetainedContent(RecordingReadRefusal),
    Recording(RecordingRefusal),
}
impl From<RecordingRefusal> for RecordingSnapshotRefusal {
    fn from(value: RecordingRefusal) -> Self {
        Self::Recording(value)
    }
}
/// A selected snapshot reference fixes the exact byte extent before Play. Each
/// sample has a fixed representation, including failures. A partial chunk cannot
/// silently change that extent or consume a different generation.
pub struct PreparedRecordingSnapshot {
    chunk: PreparedRecordingChunk,
    samples: usize,
    encoded_reference: alloc::vec::Vec<u8>,
}
/// One sealed generation retained by its producer. This is volatile custody,
/// not publication or durable retirement; the producer must independently
/// admit its storage and keep this value until the authorized transition.
pub struct PendingRecordingSnapshot {
    content: String,
    samples: usize,
    encoded_reference: alloc::vec::Vec<u8>,
}
impl PendingRecordingSnapshot {
    /// Recover the producer's sealed bytes from its durable residence. The
    /// caller supplies the retained producer context and selected reference
    /// independently of these bytes. Recovery confers no authority to send.
    pub fn recover(
        context: RecordingContext<'_>,
        contract: &ObservationContract,
        samples: usize,
        selected: &BoundedResourceRef,
        retained_reference: &[u8],
        content: &str,
    ) -> Result<Self, RecordingSnapshotRefusal> {
        use RecordingSnapshotRefusal as E;
        if !(1..=MAXIMUM_CHUNK_SAMPLES).contains(&samples) {
            return Err(E::Samples);
        }
        validate_reference(selected)?;
        if content.len() as u64 != selected.extent.bytes {
            return Err(E::Extent);
        }
        let encoded_reference = selected.encode().map_err(E::Reference)?;
        if retained_reference != encoded_reference {
            return Err(E::RetainedReference);
        }
        let mut reader = PreparedRecordingReader::prepare(context, contract)?;
        reader.read(content).map_err(E::RetainedContent)?;
        if reader.len() != samples {
            return Err(E::Incomplete);
        }
        Ok(Self {
            content: String::from(content),
            samples,
            encoded_reference,
        })
    }

    /// The exact immutable JSON originally sealed by this producer.
    pub fn content(&self) -> &str {
        &self.content
    }
    /// Check producer provenance against independently retained current facts.
    /// The identifiers in received JSON or an authentication challenge do not
    /// supply these facts. This comparison performs no allocation.
    pub fn matches_context(&self, context: RecordingContext<'_>) -> bool {
        let content = self.content.as_str();
        [
            ("\"host\":\"", context.host.as_str()),
            ("\"boot\":\"", context.boot.as_str()),
            ("\"plan\":\"", context.plan.as_str()),
            ("\"play\":\"", context.play.as_str()),
        ]
        .iter()
        .all(|(field, expected)| {
            let Some((_, rest)) = content.split_once(field) else {
                return false;
            };
            let Some((encoded, _)) = rest.split_once('"') else {
                return false;
            };
            let bytes = expected.as_bytes();
            if encoded.len() != bytes.len() * 2 {
                return false;
            }
            const HEX: &[u8; 16] = b"0123456789abcdef";
            encoded
                .as_bytes()
                .as_chunks::<2>()
                .0
                .iter()
                .zip(bytes)
                .all(|(pair, byte)| {
                    pair[0] == HEX[usize::from(byte >> 4)] && pair[1] == HEX[usize::from(byte & 15)]
                })
        })
    }
    pub fn sample_count(&self) -> usize {
        self.samples
    }

    pub fn expected_reference(&self) -> &[u8] {
        &self.encoded_reference
    }
    pub fn reference_scope(&self) -> [u8; 32] {
        reference_scope_bytes(&self.encoded_reference)
    }
}
impl PreparedRecordingSnapshot {
    /// Calculate construction material before the Root selects a generation.
    /// No samples, storage effects or authority are needed to know this extent.
    pub fn content_bytes(
        context: RecordingContext<'_>,
        contract: &ObservationContract,
        samples: usize,
    ) -> Result<usize, RecordingSnapshotRefusal> {
        if !(1..=MAXIMUM_CHUNK_SAMPLES).contains(&samples) {
            return Err(RecordingSnapshotRefusal::Samples);
        }
        let chunk = PreparedRecordingChunk::prepare(context, contract)?;
        Ok(chunk.prefix.len() + samples * SAMPLE_BYTES * 2 + 2)
    }
    /// The caller obtains this reference through ordinary placement/resource
    /// admission. Validating content here confers neither possession nor storage
    /// authority; the existing snapshot Host Call must still enforce both.
    pub fn prepare(
        context: RecordingContext<'_>,
        contract: &ObservationContract,
        samples: usize,
        reference: &BoundedResourceRef,
    ) -> Result<Self, RecordingSnapshotRefusal> {
        use RecordingSnapshotRefusal as E;
        if !(1..=MAXIMUM_CHUNK_SAMPLES).contains(&samples) {
            return Err(E::Samples);
        }
        validate_reference(reference)?;
        let chunk = PreparedRecordingChunk::prepare(context, contract)?;
        let bytes = chunk.prefix.len() + samples * SAMPLE_BYTES * 2 + 2;
        if bytes as u64 != reference.extent.bytes {
            return Err(E::Extent);
        }
        Ok(Self {
            chunk,
            samples,
            encoded_reference: reference.encode().map_err(E::Reference)?,
        })
    }
    /// Access only the bounded append operation. The fixed publication shape
    /// cannot be mutated through an unguarded chunk reference.
    pub fn append(
        &mut self,
        sequence: u64,
        sampled_at_boot_ms: u64,
        disposition: RecordingDisposition,
        observation: Option<&[u8]>,
    ) -> Result<ChunkAppend, RecordingSnapshotRefusal> {
        self.check_room(sequence)?;
        Ok(self
            .chunk
            .append(sequence, sampled_at_boot_ms, disposition, observation)?)
    }
    fn check_room(&self, sequence: u64) -> Result<(), RecordingSnapshotRefusal> {
        if self.chunk.sealed {
            return Err(RecordingRefusal::Sealed.into());
        }
        // Existing duplicates remain idempotent even at the selected capacity.
        if self.chunk.count == self.samples
            && !self.chunk.samples[..self.chunk.count]
                .iter()
                .any(|sample| sample[..8] == sequence.to_le_bytes())
        {
            return Err(RecordingRefusal::Full.into());
        }
        Ok(())
    }
    pub fn len(&self) -> usize {
        self.chunk.len()
    }
    pub fn is_empty(&self) -> bool {
        self.chunk.is_empty()
    }
    /// Exact JSON input to the existing resource snapshot publication Fore.
    /// A partial flush requires separately admitted content/generation, never a
    /// hidden alteration of this immutable reference. Refusal preserves the chunk.
    pub fn seal(&mut self) -> Result<&str, RecordingSnapshotRefusal> {
        if self.chunk.len() != self.samples {
            return Err(RecordingSnapshotRefusal::Incomplete);
        }
        Ok(self.chunk.seal()?)
    }
    /// Transfer the full selected generation from its producer-owned slot.
    /// Refusal leaves an incomplete generation in the original slot unchanged.
    pub fn take_pending(
        slot: &mut Option<Self>,
    ) -> Result<PendingRecordingSnapshot, RecordingSnapshotRefusal> {
        slot.as_mut()
            .ok_or(RecordingSnapshotRefusal::Absent)?
            .seal()?;
        let snapshot = slot.take().expect("sealed producer slot");
        Ok(PendingRecordingSnapshot {
            content: snapshot.chunk.output,
            samples: snapshot.samples,
            encoded_reference: snapshot.encoded_reference,
        })
    }
    /// Scope for authentication of this snapshot's exact selected reference.
    /// This says nothing about publication completion or producer retirement.
    pub fn reference_scope(&self) -> [u8; 32] {
        reference_scope_bytes(&self.encoded_reference)
    }
    /// Exact output expected from a successful selected snapshot Host Call.
    /// Equality alone does not prove durable completion.
    pub fn expected_reference(&self) -> &[u8] {
        &self.encoded_reference
    }
}

fn validate_reference(reference: &BoundedResourceRef) -> Result<(), RecordingSnapshotRefusal> {
    use RecordingSnapshotRefusal as E;
    reference.validate().map_err(E::Reference)?;
    if reference.extent.bytes > MAXIMUM_CHUNK_BYTES as u64
        || reference.access_class.as_str() != "resource/snapshot@1"
        || reference.content_profile.as_str() != "text/json-utf8@1"
        || reference.extent.items != Some(1)
    {
        return Err(E::Extent);
    }
    Ok(())
}
