//! Custody of one text packet through admission and its device receipt.
use super::*;

pub(super) struct InFlightReading {
    pub(super) packet: ObservedReadingPacket,
    pub(super) inputs: [Vec<u8>; 2],
    pub(super) submitted: usize,
    pub(super) text: String,
}

impl InFlightReading {
    pub(super) fn prepare(
        segment: SpokenSegment,
        ordinal: u64,
        play: &ActivePlayIdentity,
        provider_sha256: &str,
    ) -> Result<Self, String> {
        let text = segment.segment.text.clone();
        let packet = ObservedReadingPacket::prepare(
            segment,
            ordinal,
            play.clone(),
            provider_sha256.to_owned(),
        )
        .map_err(|error| format!("prepare spoken reading packet: {error:?}"))?;
        let segment = packet
            .segment_bytes()
            .map_err(|error| format!("{error:?}"))?;
        let completion = packet
            .completion_bytes()
            .map_err(|error| format!("{error:?}"))?;
        Ok(Self {
            packet,
            inputs: [segment, completion],
            submitted: 0,
            text,
        })
    }

    pub(super) fn fully_submitted(&self) -> bool {
        self.submitted == self.inputs.len()
    }
}
