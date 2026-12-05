//! Append one committed publication with the producer's measured acquisition time.
use super::{PublicationChannel, PublicationSnapshot};
use conduit_core::{
    validate_canonical_structured_value, BorrowedStructuredValue, PreparedLinkedStructuredComposer,
    StructuredInfoRefusal,
};
use conduit_dht11_observation::{
    recording::{
        ChunkAppend, PreparedRecordingSnapshot, RecordingDisposition, RecordingSnapshotRefusal,
    },
    OBSERVATION_TYPE_BYTES,
};

#[derive(Debug, PartialEq, Eq)]
pub enum PublicationRecordingRefusal {
    NoAcquisition,
    Publication(StructuredInfoRefusal),
    Recording(RecordingSnapshotRefusal),
}

impl PublicationSnapshot<'_> {
    /// The producer must independently bind this publication to the one
    /// admitted capture request that produced it. Scratch is caller funded.
    pub fn append_acquired(
        &self,
        sampled_at_boot_ms: u64,
        recording: &mut PreparedRecordingSnapshot,
        scratch: &mut [u8],
    ) -> Result<ChunkAppend, PublicationRecordingRefusal> {
        use PublicationRecordingRefusal as E;
        use RecordingDisposition as D;
        self.channel
            .validate_value(self.canonical)
            .map_err(E::Publication)?;
        let (disposition, observation) = match self.channel {
            PublicationChannel::CaptureTimeout => (D::CaptureTimeout, None),
            PublicationChannel::ProviderFailure => (D::ProviderFailed, None),
            PublicationChannel::GeometryRefusal => return Err(E::NoAcquisition),
            PublicationChannel::Reading => {
                let result =
                    validate_canonical_structured_value(self.canonical).map_err(E::Publication)?;
                if let Some(observation) = result
                    .variant_payload("observation")
                    .map_err(E::Publication)?
                {
                    let composer = PreparedLinkedStructuredComposer::new(
                        OBSERVATION_TYPE_BYTES,
                        scratch.len(),
                    )
                    .map_err(E::Publication)?;
                    let bytes = composer
                        .encode_into(BorrowedStructuredValue::Canonical(observation), scratch)
                        .map_err(E::Publication)?;
                    (D::Available, Some(bytes))
                } else {
                    let unavailable = result
                        .variant_payload("unavailable")
                        .map_err(E::Publication)?
                        .ok_or(E::Publication(StructuredInfoRefusal::WrongType))?;
                    let reason = match unavailable.variant_tag().map_err(E::Publication)? {
                        "short-frame" => D::ShortFrame,
                        "malformed-length" => D::MalformedLength,
                        "checksum" => D::Checksum,
                        "invalid-payload" => D::InvalidPayload,
                        _ => return Err(E::Publication(StructuredInfoRefusal::WrongType)),
                    };
                    (reason, None)
                }
            }
        };
        recording
            .append(self.sequence, sampled_at_boot_ms, disposition, observation)
            .map_err(E::Recording)
    }
}
