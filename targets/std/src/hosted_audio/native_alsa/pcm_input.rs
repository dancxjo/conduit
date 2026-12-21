//! Bounded custody from a typed audio/play input to physical writes.

use super::{
    super::{
        PlaybackRenderReference, RenderReferenceRefusal, PERIOD_FRAMES, SAMPLE_RATE_HZ,
        SOURCE_CLOCK_ID,
    },
    NativeAlsaPlayback, NativeAlsaRefusal, NativeAlsaWrite,
};
use conduit_audio::{PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativePcmInputRefusal {
    InvalidPcm,
    DiscontinuousInput,
    Busy,
    Idle,
    Device(NativeAlsaRefusal),
    Reference(RenderReferenceRefusal),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativePcmInputProgress {
    Pending,
    Accepted { frames: usize, block_complete: bool },
}

/// One fixed input block. The caller admits this storage before starting the
/// Host Call and retains it until the selected device has accepted the block.
pub struct NativePcmInput {
    samples: [[i16; 2]; PERIOD_FRAMES as usize],
    length: usize,
    offset: usize,
    next_source_frame: Option<u64>,
}

impl NativePcmInput {
    pub const fn new() -> Self {
        Self {
            samples: [[0; 2]; PERIOD_FRAMES as usize],
            length: 0,
            offset: 0,
            next_source_frame: None,
        }
    }

    pub fn accept_block(&mut self, encoded: &[u8]) -> Result<(), NativePcmInputRefusal> {
        use NativePcmInputRefusal as Refusal;
        if self.offset != self.length {
            return Err(Refusal::Busy);
        }
        let (header, bytes) =
            PcmFrameHeader::decode_frame(encoded).map_err(|_| Refusal::InvalidPcm)?;
        if header.representation != PcmSampleRepresentation::Signed16LittleEndian
            || header.sample_rate_hz != SAMPLE_RATE_HZ
            || header.layout != PcmChannelLayout::StereoLeftRight
            || header.frame_count > PERIOD_FRAMES
            || header.clock_id != SOURCE_CLOCK_ID
        {
            return Err(Refusal::InvalidPcm);
        }
        if !header.discontinuity
            && self
                .next_source_frame
                .is_some_and(|frame| frame != header.start_frame)
        {
            return Err(Refusal::DiscontinuousInput);
        }
        let next = header
            .start_frame
            .checked_add(u64::from(header.frame_count))
            .ok_or(Refusal::InvalidPcm)?;
        for (sample, bytes) in self.samples.iter_mut().zip(bytes.as_chunks::<4>().0) {
            *sample = [
                i16::from_le_bytes([bytes[0], bytes[1]]),
                i16::from_le_bytes([bytes[2], bytes[3]]),
            ];
        }
        self.length = usize::from(header.frame_count);
        self.offset = 0;
        self.next_source_frame = Some(next);
        Ok(())
    }

    /// A single nonwaiting attempt. The physical frame counter is independent
    /// of the source block's address. Only an accepted prefix enters reference.
    pub fn poll(
        &mut self,
        playback: &mut NativeAlsaPlayback<'_>,
        reference: &mut PlaybackRenderReference<'_>,
    ) -> Result<NativePcmInputProgress, NativePcmInputRefusal> {
        use NativePcmInputRefusal as Refusal;
        if self.offset == self.length {
            return Err(Refusal::Idle);
        }
        let write = match reference.reserve(
            playback.accepted_frames(),
            &self.samples[self.offset..self.length],
        ) {
            Ok(write) => write,
            Err(RenderReferenceRefusal::Full) => return Ok(NativePcmInputProgress::Pending),
            Err(error) => return Err(Refusal::Reference(error)),
        };
        match playback
            .poll_write(write.samples())
            .map_err(Refusal::Device)?
        {
            NativeAlsaWrite::Pending => Ok(NativePcmInputProgress::Pending),
            NativeAlsaWrite::Accepted(frames) => {
                write.complete(frames).map_err(Refusal::Reference)?;
                self.offset += frames;
                Ok(NativePcmInputProgress::Accepted {
                    frames,
                    block_complete: self.offset == self.length,
                })
            }
        }
    }
}

impl Default for NativePcmInput {
    fn default() -> Self {
        Self::new()
    }
}
