//! Canonical finite PCM clip composed from exact contiguous PCM frames.

use crate::{
    PcmClipProfile, PcmFrameHeader, MAXIMUM_PCM_FRAMES_PER_BLOCK, PCM_FRAME_HEADER_ENCODED_LEN,
};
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

/// Encode one contiguous PCM extent into caller-owned clip storage.
/// The header supplies the profile and starting clock position. The payload
/// determines the total frame count and is split at the maximum block size.
pub fn encode_contiguous_pcm_clip_into(
    first_frame: PcmFrameHeader,
    pcm: &[u8],
    output: &mut [u8],
) -> Result<usize, PcmClipError> {
    if first_frame.discontinuity() {
        return Err(PcmClipError::Discontinuity);
    }
    let start_frame = first_frame.start_frame();
    let sample_bytes = usize::from(first_frame.representation().bytes_per_sample())
        * usize::from(first_frame.layout().channels());
    if pcm.is_empty() {
        return Err(PcmClipError::Empty);
    }
    if !pcm.len().is_multiple_of(sample_bytes) {
        return Err(PcmClipError::MalformedFrame);
    }
    let frame_count = u32::try_from(pcm.len() / sample_bytes)
        .ok()
        .filter(|count| *count <= MAXIMUM_PCM_CLIP_FRAMES)
        .ok_or(PcmClipError::BoundExceeded)?;
    start_frame
        .checked_add(u64::from(frame_count))
        .ok_or(PcmClipError::FrameCountOverflow)?;
    let block_bytes = usize::from(MAXIMUM_PCM_FRAMES_PER_BLOCK) * sample_bytes;
    let block_count = pcm.len().div_ceil(block_bytes);
    if block_count > MAXIMUM_PCM_CLIP_BLOCKS {
        return Err(PcmClipError::TooManyBlocks);
    }
    let block_overhead = 4 + PCM_FRAME_HEADER_ENCODED_LEN;
    let bytes = HEADER_BYTES + pcm.len() + block_count * block_overhead;
    if bytes > MAXIMUM_PCM_CLIP_BYTES || bytes > output.len() {
        return Err(PcmClipError::BoundExceeded);
    }
    // Validate profile scalar bounds before writing any part of the clip.
    let make_header = |count, start| {
        PcmFrameHeader::new(
            first_frame.representation(),
            first_frame.sample_rate_hz(),
            first_frame.layout(),
            count,
            first_frame.clock_id(),
            start,
            false,
        )
        .map_err(|_| PcmClipError::MalformedFrame)
    };
    make_header(1, start_frame)?;
    output[..8].copy_from_slice(MAGIC);
    output[8..10].copy_from_slice(&(block_count as u16).to_le_bytes());
    output[10..HEADER_BYTES].copy_from_slice(&frame_count.to_le_bytes());

    let mut offset = HEADER_BYTES;
    let mut cursor = start_frame;
    for block in pcm.chunks(block_bytes) {
        let count = (block.len() / sample_bytes) as u16;
        let header = make_header(count, cursor)?;
        let encoded_length = (PCM_FRAME_HEADER_ENCODED_LEN + block.len()) as u32;
        output[offset..offset + 4].copy_from_slice(&encoded_length.to_le_bytes());
        output[offset + 4..offset + block_overhead].copy_from_slice(&header.encode());
        let end = offset + block_overhead + block.len();
        output[offset + block_overhead..end].copy_from_slice(block);
        offset = end;
        cursor += u64::from(count);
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
    use alloc::vec;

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
    fn contiguous_writer_matches_canonical_clip_with_a_short_final_block() {
        let block = MAXIMUM_PCM_FRAMES_PER_BLOCK as usize;
        let first = frame(20, &vec![19; block]);
        let last = frame(20 + block as u64, &[-9]);
        let canonical = encode_pcm_clip(&[&first, &last]).unwrap();
        let (header, first_samples) = PcmFrameHeader::decode_frame(&first).unwrap();
        let (_, last_samples) = PcmFrameHeader::decode_frame(&last).unwrap();
        let pcm = [first_samples, last_samples].concat();
        let mut output = vec![0xaa; canonical.len()];
        let short = output.len() - 1;
        assert_eq!(
            encode_contiguous_pcm_clip_into(header, &pcm, &mut output[..short]),
            Err(PcmClipError::BoundExceeded)
        );
        assert!(output.iter().all(|byte| *byte == 0xaa));
        let length = encode_contiguous_pcm_clip_into(header, &pcm, &mut output).unwrap();
        assert_eq!(&output[..length], canonical);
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
