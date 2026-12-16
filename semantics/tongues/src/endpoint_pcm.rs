//! Adapt arbitrary carrier boundaries to the 10 ms Tongues detector cadence.

use conduit_audio::{PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation};

pub const ENDPOINT_SAMPLE_RATE_HZ: u32 = 16_000;
pub const ENDPOINT_FRAME_SAMPLES: usize = 160;
pub const ENDPOINT_FRAME_BYTES: usize = ENDPOINT_FRAME_SAMPLES * 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndpointPcmRefusal {
    MalformedCarrier,
    UnsupportedProfile,
    ClockChanged,
    Discontinuity,
    NonContiguous { expected: u64, received: u64 },
    PositionOverflow,
}

/// Holds at most one detector frame. A caller must clear its detector state
/// alongside this adapter when abandoning an interrupted source extent.
pub struct EndpointPcmFramer {
    clock_and_next_sample: Option<(u64, u64)>,
    frame: [u8; ENDPOINT_FRAME_BYTES],
    used: usize,
}

impl Default for EndpointPcmFramer {
    fn default() -> Self {
        Self {
            clock_and_next_sample: None,
            frame: [0; ENDPOINT_FRAME_BYTES],
            used: 0,
        }
    }
}

impl EndpointPcmFramer {
    /// Emit complete detector frames to an in-process consumer. This operation
    /// is allocation-free and a refusal leaves both the state and callback
    /// untouched. The callback is for local processing, not queue admission.
    pub fn push(
        &mut self,
        carrier: &[u8],
        mut consume: impl FnMut(u64, &[u8; ENDPOINT_FRAME_BYTES]),
    ) -> Result<(), EndpointPcmRefusal> {
        let (header, mut payload) = PcmFrameHeader::decode_frame(carrier)
            .map_err(|_| EndpointPcmRefusal::MalformedCarrier)?;
        if header.sample_rate_hz() != ENDPOINT_SAMPLE_RATE_HZ
            || header.layout() != PcmChannelLayout::Mono
            || header.representation() != PcmSampleRepresentation::Signed16LittleEndian
        {
            return Err(EndpointPcmRefusal::UnsupportedProfile);
        }
        if header.discontinuity() {
            return Err(EndpointPcmRefusal::Discontinuity);
        }
        let clock = header.clock_id();
        let mut position = header.start_frame();
        if let Some((previous_clock, expected)) = self.clock_and_next_sample {
            if clock != previous_clock {
                return Err(EndpointPcmRefusal::ClockChanged);
            }
            if position != expected {
                return Err(EndpointPcmRefusal::NonContiguous {
                    expected,
                    received: position,
                });
            }
        }
        let end = position
            .checked_add(u64::from(header.frame_count()))
            .ok_or(EndpointPcmRefusal::PositionOverflow)?;

        while !payload.is_empty() {
            let copied = payload.len().min(ENDPOINT_FRAME_BYTES - self.used);
            let next_used = self.used + copied;
            self.frame[self.used..next_used].copy_from_slice(&payload[..copied]);
            self.used = next_used;
            payload = &payload[copied..];
            position += (copied / 2) as u64;
            if self.used == ENDPOINT_FRAME_BYTES {
                consume(position - ENDPOINT_FRAME_SAMPLES as u64, &self.frame);
                self.used = 0;
            }
        }
        self.clock_and_next_sample = Some((clock, end));
        Ok(())
    }

    /// Drop any incomplete detector frame at the end of the source extent.
    pub fn reset(&mut self) {
        self.clock_and_next_sample = None;
        self.used = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn carrier(clock: u64, start: u64, samples: u16, value: u8) -> Vec<u8> {
        PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            ENDPOINT_SAMPLE_RATE_HZ,
            PcmChannelLayout::Mono,
            samples,
            clock,
            start,
            false,
        )
        .unwrap()
        .encode_frame(&vec![value; usize::from(samples) * 2])
        .unwrap()
    }

    #[test]
    fn reblocks_without_padding_and_preserves_capture_position() {
        let mut framer = EndpointPcmFramer::default();
        framer
            .push(&carrier(7, 680, 41, 1), |_, _| panic!("partial frame"))
            .unwrap();
        let mut frames = Vec::new();
        framer
            .push(&carrier(7, 721, 286, 2), |start, pcm| {
                frames.push((start, *pcm))
            })
            .unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!((frames[0].0, frames[1].0), (680, 840));
        assert_eq!(&frames[0].1[..82], &[1; 82]);
        assert_eq!(&frames[0].1[82..], &[2; 238]);
        assert_eq!(frames[1].1, [2; ENDPOINT_FRAME_BYTES]);
        framer.reset();
        framer
            .push(&carrier(8, 0, 159, 3), |_, _| panic!("stale tail"))
            .unwrap();
    }

    #[test]
    fn refuses_gaps_and_clock_changes_without_consuming_the_retained_tail() {
        let mut framer = EndpointPcmFramer::default();
        framer
            .push(&carrier(7, 100, 80, 1), |_, _| panic!("partial frame"))
            .unwrap();
        assert_eq!(
            framer.push(&carrier(7, 181, 160, 2), |_, _| panic!("gapped")),
            Err(EndpointPcmRefusal::NonContiguous {
                expected: 180,
                received: 181
            })
        );
        assert_eq!(
            framer.push(&carrier(8, 180, 160, 2), |_, _| panic!("new clock")),
            Err(EndpointPcmRefusal::ClockChanged)
        );
        framer
            .push(&carrier(7, 180, 80, 2), |start, pcm| {
                assert_eq!(start, 100);
                assert_eq!(&pcm[..160], &[1; 160]);
                assert_eq!(&pcm[160..], &[2; 160]);
            })
            .unwrap();
    }
}
