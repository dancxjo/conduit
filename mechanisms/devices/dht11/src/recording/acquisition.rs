//! Transfer the DHT11 observation Fore result into an admitted recording.
use super::{
    ChunkAppend, PreparedRecordingSnapshot, RecordingDisposition, RecordingSnapshotRefusal,
};
use crate::{MAXIMUM_BYTES, OBSERVATION_TYPE_BYTES, RESULT_TYPE_BYTES};
use conduit_core::{
    validate_canonical_structured_value, BorrowedStructuredValue, PreparedLinkedStructuredComposer,
    StructuredInfoRefusal,
};

#[derive(Debug, PartialEq, Eq)]
pub enum ObservationRecordingRefusal {
    Result(StructuredInfoRefusal),
    Recording(RecordingSnapshotRefusal),
}

impl PreparedRecordingSnapshot {
    /// The producer supplies the sequence and acquisition time from its
    /// admitted capture. This adapter validates the exact Fore Type and writes
    /// into the existing recording and caller-funded scratch.
    pub fn append_observation_result(
        &mut self,
        sequence: u64,
        sampled_at_boot_ms: u64,
        canonical: &[u8],
        scratch: &mut [u8],
    ) -> Result<ChunkAppend, ObservationRecordingRefusal> {
        use ObservationRecordingRefusal as E;
        use RecordingDisposition as D;
        if canonical.len() > MAXIMUM_BYTES as usize {
            return Err(E::Result(StructuredInfoRefusal::CanonicalEncodingTooLarge));
        }
        let result = validate_canonical_structured_value(canonical).map_err(E::Result)?;
        if result.type_bytes() != RESULT_TYPE_BYTES {
            return Err(E::Result(StructuredInfoRefusal::WrongType));
        }
        let (disposition, observation) =
            if let Some(observation) = result.variant_payload("observation").map_err(E::Result)? {
                let composer =
                    PreparedLinkedStructuredComposer::new(OBSERVATION_TYPE_BYTES, scratch.len())
                        .map_err(E::Result)?;
                let observation = composer
                    .encode_into(BorrowedStructuredValue::Canonical(observation), scratch)
                    .map_err(E::Result)?;
                (D::Available, Some(observation))
            } else {
                let unavailable = result
                    .variant_payload("unavailable")
                    .map_err(E::Result)?
                    .ok_or(E::Result(StructuredInfoRefusal::WrongType))?;
                let disposition = match unavailable.variant_tag().map_err(E::Result)? {
                    "short-frame" => D::ShortFrame,
                    "malformed-length" => D::MalformedLength,
                    "checksum" => D::Checksum,
                    "invalid-payload" => D::InvalidPayload,
                    _ => return Err(E::Result(StructuredInfoRefusal::WrongType)),
                };
                (disposition, None)
            };
        self.append(sequence, sampled_at_boot_ms, disposition, observation)
            .map_err(E::Recording)
    }
}
