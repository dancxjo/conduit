//! Append one committed publication with the producer's measured acquisition time.
use super::{CommittedAcquisition, PublicationChannel, PublicationSnapshot};
use conduit_core::StructuredInfoRefusal;
use conduit_dht11_observation::recording::{
    ChunkAppend, ObservationRecordingRefusal, PreparedRecordingSnapshot, RecordingDisposition,
    RecordingSnapshotRefusal,
};

#[derive(Debug, PartialEq, Eq)]
pub enum PublicationRecordingRefusal {
    NoAcquisition,
    Publication(StructuredInfoRefusal),
    Recording(RecordingSnapshotRefusal),
}

impl CommittedAcquisition<'_> {
    /// Append the exact committed publication and its paired Boot time.
    /// Scratch and recording capacity are supplied by the prepared producer.
    pub fn append_recording(
        &self,
        recording: &mut PreparedRecordingSnapshot,
        scratch: &mut [u8],
    ) -> Result<ChunkAppend, PublicationRecordingRefusal> {
        let sampled_at_boot_ms = self
            .sampled_at_boot_ms()
            .ok_or(PublicationRecordingRefusal::NoAcquisition)?;
        self.publication()
            .append_acquired(sampled_at_boot_ms, recording, scratch)
    }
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
        if self.channel == PublicationChannel::Reading {
            return recording
                .append_observation_result(
                    self.sequence,
                    sampled_at_boot_ms,
                    self.canonical,
                    scratch,
                )
                .map_err(|refusal| match refusal {
                    ObservationRecordingRefusal::Result(error) => E::Publication(error),
                    ObservationRecordingRefusal::Recording(error) => E::Recording(error),
                });
        }
        self.channel
            .validate_value(self.canonical)
            .map_err(E::Publication)?;
        let disposition = match self.channel {
            PublicationChannel::CaptureTimeout => D::CaptureTimeout,
            PublicationChannel::ProviderFailure => D::ProviderFailed,
            PublicationChannel::GeometryRefusal => return Err(E::NoAcquisition),
            PublicationChannel::Reading => unreachable!("reading transferred above"),
        };
        recording
            .append(self.sequence, sampled_at_boot_ms, disposition, None)
            .map_err(E::Recording)
    }
}
