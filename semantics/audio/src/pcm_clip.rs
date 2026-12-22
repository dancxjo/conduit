//! Canonical finite PCM clip composed from exact contiguous PCM frames.

use crate::{PcmClipProfile, PcmFrameHeader, PCM_FRAME_HEADER_ENCODED_LEN};
use alloc::vec::Vec;

pub const AUDIO_PCM_CLIP_INFO_ID: &str = "audio/pcm-clip@1";
pub const MAXIMUM_PCM_CLIP_BLOCKS: usize = 64;
pub const MAXIMUM_PCM_CLIP_FRAMES: u32 = 96_000;
pub const MAXIMUM_PCM_CLIP_BYTES: usize = 786_432;

const MAGIC: &[u8; 8] = b"CDTPCM01";
const HEADER_BYTES: usize = 14;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PcmClipError {
    Empty,
    TooManyBlocks,
    BoundExceeded,
    MalformedFrame,
    MixedProfile,
    MixedClock,
    Discontinuity,
    NonContiguous,
    FrameCountOverflow,
    DeclaredExtentMismatch,
    TrailingBytes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PcmClipFrame<'a> {
    pub header: PcmFrameHeader,
    pub payload: &'a [u8],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PcmClip<'a> {
    pub profile: PcmClipProfile,
    pub frame_count: u32,
    pub blocks: Vec<PcmClipFrame<'a>>,
}

pub fn encode_pcm_clip(frames: &[&[u8]]) -> Result<Vec<u8>, PcmClipError> {
    let decoded = validate_frames(frames)?;
    let frames_bytes = frames.iter().try_fold(0_usize, |total, frame| {
        total
            .checked_add(4)
            .and_then(|total| total.checked_add(frame.len()))
            .ok_or(PcmClipError::BoundExceeded)
    })?;
    let capacity = HEADER_BYTES
        .checked_add(frames_bytes)
        .ok_or(PcmClipError::BoundExceeded)?;
    if capacity > MAXIMUM_PCM_CLIP_BYTES {
        return Err(PcmClipError::BoundExceeded);
    }
    let mut encoded = Vec::with_capacity(capacity);
    encoded.extend_from_slice(MAGIC);
    encoded.extend_from_slice(&(frames.len() as u16).to_le_bytes());
    encoded.extend_from_slice(&decoded.frame_count.to_le_bytes());
    for frame in frames {
        encoded.extend_from_slice(&(frame.len() as u32).to_le_bytes());
        encoded.extend_from_slice(frame);
    }
    Ok(encoded)
}

/// Encode contiguous PCM into already admitted storage with canonical block headers.
pub fn encode_contiguous_pcm_clip_into(
    profile: PcmFrameHeader,
    pcm: &[u8],
    output: &mut [u8],
) -> Result<usize, PcmClipError> {
    if pcm.is_empty() {
        return Err(PcmClipError::Empty);
    }
    if profile.discontinuity() {
        return Err(PcmClipError::Discontinuity);
    }
    let width = usize::from(profile.layout().channels())
        * usize::from(profile.representation().bytes_per_sample());
    if !pcm.len().is_multiple_of(width) {
        return Err(PcmClipError::MalformedFrame);
    }
    let frames = pcm.len() / width;
    if frames > MAXIMUM_PCM_CLIP_FRAMES as usize {
        return Err(PcmClipError::FrameCountOverflow);
    }
    profile
        .start_frame()
        .checked_add(frames as u64)
        .ok_or(PcmClipError::FrameCountOverflow)?;
    let block_frames = usize::from(crate::MAXIMUM_PCM_FRAMES_PER_BLOCK);
    let blocks = frames.div_ceil(block_frames);
    if blocks > MAXIMUM_PCM_CLIP_BLOCKS {
        return Err(PcmClipError::TooManyBlocks);
    }
    let bytes = HEADER_BYTES + blocks * (4 + PCM_FRAME_HEADER_ENCODED_LEN) + pcm.len();
    if bytes > output.len() || bytes > MAXIMUM_PCM_CLIP_BYTES {
        return Err(PcmClipError::BoundExceeded);
    }
    output[..8].copy_from_slice(MAGIC);
    output[8..10].copy_from_slice(&(blocks as u16).to_le_bytes());
    output[10..14].copy_from_slice(&(frames as u32).to_le_bytes());
    let mut offset = HEADER_BYTES;
    for (block, payload) in pcm.chunks(block_frames * width).enumerate() {
        let header = PcmFrameHeader::new(
            profile.representation(),
            profile.sample_rate_hz(),
            profile.layout(),
            (payload.len() / width) as u16,
            profile.clock_id(),
            profile.start_frame() + (block * block_frames) as u64,
            false,
        )
        .map_err(|_| PcmClipError::MalformedFrame)?;
        let extent = PCM_FRAME_HEADER_ENCODED_LEN + payload.len();
        output[offset..offset + 4].copy_from_slice(&(extent as u32).to_le_bytes());
        offset += 4;
        output[offset..offset + PCM_FRAME_HEADER_ENCODED_LEN].copy_from_slice(&header.encode());
        offset += PCM_FRAME_HEADER_ENCODED_LEN;
        output[offset..offset + payload.len()].copy_from_slice(payload);
        offset += payload.len();
    }
    Ok(bytes)
}

/// An immutable, fully validated clip borrowed from admitted input storage.
/// Construction checks the complete envelope and frame sequence before exposing
/// any block. Construction and iteration neither allocate nor copy PCM bytes.
#[derive(Debug, Clone, Copy)]
pub struct PcmClipView<'a> {
    encoded: &'a [u8],
    profile: PcmClipProfile,
    frame_count: u32,
    block_count: usize,
}
impl<'a> PcmClipView<'a> {
    pub fn decode(encoded: &'a [u8]) -> Result<Self, PcmClipError> {
        if encoded.len() > MAXIMUM_PCM_CLIP_BYTES {
            return Err(PcmClipError::BoundExceeded);
        }
        if encoded.len() < HEADER_BYTES || encoded.get(..8) != Some(MAGIC) {
            return Err(PcmClipError::MalformedFrame);
        }
        let block_count = u16::from_le_bytes([encoded[8], encoded[9]]) as usize;
        if block_count == 0 {
            return Err(PcmClipError::Empty);
        }
        if block_count > MAXIMUM_PCM_CLIP_BLOCKS {
            return Err(PcmClipError::TooManyBlocks);
        }
        let declared_frames = u32::from_le_bytes(encoded[10..14].try_into().unwrap());
        let mut offset = HEADER_BYTES;
        for _ in 0..block_count {
            let length_end = offset.checked_add(4).ok_or(PcmClipError::BoundExceeded)?;
            let length = encoded
                .get(offset..length_end)
                .and_then(|bytes| bytes.try_into().ok())
                .map(u32::from_le_bytes)
                .ok_or(PcmClipError::MalformedFrame)? as usize;
            if length < PCM_FRAME_HEADER_ENCODED_LEN {
                return Err(PcmClipError::MalformedFrame);
            }
            offset = length_end;
            let frame_end = offset
                .checked_add(length)
                .ok_or(PcmClipError::BoundExceeded)?;
            encoded
                .get(offset..frame_end)
                .ok_or(PcmClipError::MalformedFrame)?;
            offset = frame_end;
        }
        if offset != encoded.len() {
            return Err(PcmClipError::TrailingBytes);
        }

        let (profile, frame_count) = validate_sequence(PcmClipEncodedFrames {
            encoded,
            offset: HEADER_BYTES,
            remaining: block_count,
        })?;
        if frame_count != declared_frames {
            return Err(PcmClipError::DeclaredExtentMismatch);
        }
        Ok(Self {
            encoded,
            profile,
            frame_count,
            block_count,
        })
    }
    pub fn profile(&self) -> PcmClipProfile {
        self.profile
    }
    pub fn frame_count(&self) -> u32 {
        self.frame_count
    }
    pub fn block_count(&self) -> usize {
        self.block_count
    }
    /// Copy the complete interleaved payload into an exact, caller-owned
    /// window. Check the selected clock, format, origin and exact extent
    /// before writing. Equal byte counts do not imply equal sample rates.
    pub fn copy_payload_into(
        &self,
        expected: PcmClipProfile,
        start: u64,
        output: &mut [u8],
    ) -> Result<(), PcmClipError> {
        if self.profile.clock_id() != expected.clock_id() {
            return Err(PcmClipError::MixedClock);
        }
        if self.profile != expected {
            return Err(PcmClipError::MixedProfile);
        }
        let width = usize::from(self.profile.layout().channels())
            * usize::from(self.profile.representation().bytes_per_sample());
        if (self.frame_count as usize).checked_mul(width) != Some(output.len()) {
            return Err(PcmClipError::DeclaredExtentMismatch);
        }
        let mut frames = self.frames();
        let first = frames.next().ok_or(PcmClipError::Empty)?;
        if first.header.start_frame() != start {
            return Err(PcmClipError::NonContiguous);
        }
        let mut offset = 0;
        for frame in core::iter::once(first).chain(frames) {
            let end = offset + frame.payload.len();
            output[offset..end].copy_from_slice(frame.payload);
            offset = end;
        }
        Ok(())
    }

    /// Returns each original encoded frame, retaining its clock and offset.
    pub fn encoded_frames(&self) -> PcmClipEncodedFrames<'a> {
        PcmClipEncodedFrames {
            encoded: self.encoded,
            offset: HEADER_BYTES,
            remaining: self.block_count,
        }
    }
    pub fn frames(&self) -> impl ExactSizeIterator<Item = PcmClipFrame<'a>> + 'a {
        self.encoded_frames().map(|encoded| {
            let (header, payload) = PcmFrameHeader::decode_frame(encoded)
                .expect("immutable fully validated PCM clip frame");
            PcmClipFrame { header, payload }
        })
    }
}

/// A cursor over original bytes; only a fully validated clip can create it.
#[derive(Debug, Clone)]
pub struct PcmClipEncodedFrames<'a> {
    encoded: &'a [u8],
    offset: usize,
    remaining: usize,
}
impl<'a> Iterator for PcmClipEncodedFrames<'a> {
    type Item = &'a [u8];
    fn next(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }
        let length_end = self.offset + 4;
        let length = u32::from_le_bytes(
            self.encoded[self.offset..length_end]
                .try_into()
                .expect("validated frame length"),
        ) as usize;
        let end = length_end + length;
        let frame = &self.encoded[length_end..end];
        self.offset = end;
        self.remaining -= 1;
        Some(frame)
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}
impl ExactSizeIterator for PcmClipEncodedFrames<'_> {}
impl core::iter::FusedIterator for PcmClipEncodedFrames<'_> {}

/// Allocating convenience decoder for preparation and ordinary hosted callers.
pub fn decode_pcm_clip(encoded: &[u8]) -> Result<PcmClip<'_>, PcmClipError> {
    let view = PcmClipView::decode(encoded)?;
    Ok(PcmClip {
        profile: view.profile(),
        frame_count: view.frame_count(),
        blocks: view.frames().collect(),
    })
}

fn validate_frames<'a>(frames: &[&'a [u8]]) -> Result<PcmClip<'a>, PcmClipError> {
    if frames.is_empty() {
        return Err(PcmClipError::Empty);
    }
    if frames.len() > MAXIMUM_PCM_CLIP_BLOCKS {
        return Err(PcmClipError::TooManyBlocks);
    }
    let (profile, frame_count) = validate_sequence(frames.iter().copied())?;
    let blocks = frames
        .iter()
        .map(|encoded| {
            let (header, payload) =
                PcmFrameHeader::decode_frame(encoded).expect("validated PCM frame sequence");
            PcmClipFrame { header, payload }
        })
        .collect();
    Ok(PcmClip {
        profile,
        frame_count,
        blocks,
    })
}

fn validate_sequence<'a>(
    frames: impl IntoIterator<Item = &'a [u8]>,
) -> Result<(PcmClipProfile, u32), PcmClipError> {
    let mut profile: Option<PcmClipProfile> = None;
    let mut expected_start = None;
    let mut total_frames = 0_u32;
    for encoded in frames {
        let (header, _) =
            PcmFrameHeader::decode_frame(encoded).map_err(|_| PcmClipError::MalformedFrame)?;
        if header.discontinuity() {
            return Err(PcmClipError::Discontinuity);
        }
        let current = PcmClipProfile::new(
            header.clock_id(),
            header.layout(),
            header.representation(),
            header.sample_rate_hz(),
        )
        .map_err(|_| PcmClipError::MalformedFrame)?;
        if let Some(first) = profile {
            if current.representation() != first.representation()
                || current.sample_rate_hz() != first.sample_rate_hz()
                || current.layout() != first.layout()
            {
                return Err(PcmClipError::MixedProfile);
            }
            if current.clock_id() != first.clock_id() {
                return Err(PcmClipError::MixedClock);
            }
        } else {
            profile = Some(current);
        }
        if expected_start.is_some_and(|expected| header.start_frame() != expected) {
            return Err(PcmClipError::NonContiguous);
        }
        expected_start = Some(
            header
                .start_frame()
                .checked_add(u64::from(header.frame_count()))
                .ok_or(PcmClipError::FrameCountOverflow)?,
        );
        total_frames = total_frames
            .checked_add(u32::from(header.frame_count()))
            .ok_or(PcmClipError::FrameCountOverflow)?;
        if total_frames > MAXIMUM_PCM_CLIP_FRAMES {
            return Err(PcmClipError::BoundExceeded);
        }
    }
    Ok((profile.ok_or(PcmClipError::Empty)?, total_frames))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PcmChannelLayout, PcmSampleRepresentation};

    fn frame(start: u64, samples: &[i16]) -> Vec<u8> {
        let payload = samples
            .iter()
            .flat_map(|sample| sample.to_le_bytes())
            .collect::<Vec<_>>();
        PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            16_000,
            PcmChannelLayout::Mono,
            samples.len() as u16,
            7,
            start,
            false,
        )
        .unwrap()
        .encode_frame(&payload)
        .unwrap()
    }

    #[test]
    fn multiple_contiguous_frames_round_trip_canonically() {
        let first = frame(20, &[1, 2, 3]);
        let second = frame(23, &[4, 5]);
        let encoded = encode_pcm_clip(&[&first, &second]).unwrap();
        let decoded = decode_pcm_clip(&encoded).unwrap();
        assert_eq!(decoded.blocks.len(), 2);
        assert_eq!(decoded.frame_count, 5);
        assert_eq!(*decoded.profile.sample_rate_hz(), 16_000);
        assert_eq!(decoded.blocks[1].payload, &[4, 0, 5, 0]);
        assert_eq!(encode_pcm_clip(&[&first, &second]).unwrap(), encoded);
    }

    #[test]
    fn gaps_mixed_clocks_and_trailing_bytes_fail_distinctly() {
        let first = frame(0, &[1, 2]);
        let gap = frame(3, &[3]);
        assert_eq!(
            encode_pcm_clip(&[&first, &gap]),
            Err(PcmClipError::NonContiguous)
        );

        let payload = 3_i16.to_le_bytes();
        let wrong_clock = PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            16_000,
            PcmChannelLayout::Mono,
            1,
            8,
            2,
            false,
        )
        .unwrap()
        .encode_frame(&payload)
        .unwrap();
        assert_eq!(
            encode_pcm_clip(&[&first, &wrong_clock]),
            Err(PcmClipError::MixedClock)
        );

        let mut encoded = encode_pcm_clip(&[&first]).unwrap();
        encoded.push(0);
        assert_eq!(decode_pcm_clip(&encoded), Err(PcmClipError::TrailingBytes));
    }
}
