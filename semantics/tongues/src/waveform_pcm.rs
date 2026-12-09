//! Bounded materialization of a selected native mono waveform as PCM Flow.

use conduit_audio::{
    PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation, MAXIMUM_PCM_FRAMES_PER_BLOCK,
    PCM_FRAME_HEADER_ENCODED_LEN,
};

use crate::{MAXIMUM_PCM_BYTES, MAXIMUM_STREAM_PCM_BYTES};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaveformPcmRefusal {
    InvalidProfile,
    InvalidWaveform,
    Capacity,
    Lifecycle,
}

/// Storage for one complete provider waveform. A staged waveform cannot emit
/// PCM until the caller has acknowledged the validated native reply.
pub struct PreparedWaveformPcm {
    pcm: Box<[u8]>,
    sample_rate: u32,
    clock: u64,
    block_frames: u16,
    origin_frame: u64,
    next_frame: u64,
    maximum_total_frames: u64,
    consumed: usize,
    length: usize,
    committed: bool,
}

impl PreparedWaveformPcm {
    pub fn prepare(
        sample_rate: u32,
        clock: u64,
        block_frames: u16,
        maximum_pcm_bytes: u32,
    ) -> Result<Self, WaveformPcmRefusal> {
        if maximum_pcm_bytes > MAXIMUM_PCM_BYTES {
            return Err(WaveformPcmRefusal::InvalidProfile);
        }
        Self::prepare_stream(
            sample_rate,
            clock,
            block_frames,
            maximum_pcm_bytes,
            maximum_pcm_bytes,
        )
    }

    /// Reserve storage for one waveform and a separate cumulative PCM budget.
    pub fn prepare_stream(
        sample_rate: u32,
        clock: u64,
        block_frames: u16,
        maximum_pcm_bytes: u32,
        maximum_stream_bytes: u32,
    ) -> Result<Self, WaveformPcmRefusal> {
        Self::prepare_stream_at(
            sample_rate,
            clock,
            block_frames,
            maximum_pcm_bytes,
            maximum_stream_bytes,
            0,
        )
    }

    /// Continue an existing PCM clock with a new independent waveform budget.
    pub fn prepare_stream_at(
        sample_rate: u32,
        clock: u64,
        block_frames: u16,
        maximum_pcm_bytes: u32,
        maximum_stream_bytes: u32,
        origin_frame: u64,
    ) -> Result<Self, WaveformPcmRefusal> {
        if maximum_pcm_bytes == 0
            || maximum_pcm_bytes > maximum_stream_bytes
            || maximum_stream_bytes > MAXIMUM_STREAM_PCM_BYTES
            || !maximum_stream_bytes.is_multiple_of(2)
            || !maximum_pcm_bytes.is_multiple_of(2)
            || block_frames == 0
            || block_frames > MAXIMUM_PCM_FRAMES_PER_BLOCK
        {
            return Err(WaveformPcmRefusal::InvalidProfile);
        }
        origin_frame
            .checked_add(u64::from(maximum_stream_bytes / 2))
            .ok_or(WaveformPcmRefusal::Capacity)?;
        header(sample_rate, clock, block_frames, origin_frame)?;
        Ok(Self {
            pcm: vec![0; maximum_pcm_bytes as usize].into_boxed_slice(),
            sample_rate,
            clock,
            block_frames,
            origin_frame,
            next_frame: 0,
            maximum_total_frames: u64::from(maximum_stream_bytes / 2),
            consumed: 0,
            length: 0,
            committed: false,
        })
    }

    /// Select the bounded carrier extent before staging any output.
    pub fn select_block_frames(&mut self, frames: u16) -> Result<(), WaveformPcmRefusal> {
        if !self.is_idle() {
            return Err(WaveformPcmRefusal::Lifecycle);
        }
        if !(1..=MAXIMUM_PCM_FRAMES_PER_BLOCK).contains(&frames) {
            return Err(WaveformPcmRefusal::InvalidProfile);
        }
        self.block_frames = frames;
        Ok(())
    }

    /// Admit a new reply budget at the exact acknowledged PCM endpoint.
    /// The caller supplies this only at an explicit reply boundary.
    pub fn begin_reply(&mut self, maximum_reply_bytes: u32) -> Result<(), WaveformPcmRefusal> {
        if !self.is_idle() {
            return Err(WaveformPcmRefusal::Lifecycle);
        }
        if maximum_reply_bytes == 0
            || maximum_reply_bytes > MAXIMUM_STREAM_PCM_BYTES
            || !maximum_reply_bytes.is_multiple_of(2)
        {
            return Err(WaveformPcmRefusal::InvalidProfile);
        }
        let origin = self.committed_end_frame();
        let maximum_frames = u64::from(maximum_reply_bytes / 2);
        origin
            .checked_add(maximum_frames)
            .ok_or(WaveformPcmRefusal::Capacity)?;
        self.origin_frame = origin;
        self.next_frame = 0;
        self.maximum_total_frames = maximum_frames;
        Ok(())
    }

    /// Stages one bounded sequence of little-endian F32 samples. The reply's
    /// selected tensor profile must already have checked rank and channel shape.
    pub fn stage(&mut self, frames: u32, little_endian: &[u8]) -> Result<(), WaveformPcmRefusal> {
        if self.length != 0 {
            return Err(WaveformPcmRefusal::Lifecycle);
        }
        let frames = frames as usize;
        let end = self
            .next_frame
            .checked_add(frames as u64)
            .ok_or(WaveformPcmRefusal::Capacity)?;
        if frames > self.pcm.len() / 2 || end > self.maximum_total_frames {
            return Err(WaveformPcmRefusal::Capacity);
        }
        if frames == 0 || frames.checked_mul(4) != Some(little_endian.len()) {
            return Err(WaveformPcmRefusal::InvalidWaveform);
        }
        for (sample, pcm) in little_endian
            .chunks_exact(4)
            .zip(self.pcm.chunks_exact_mut(2))
        {
            let value = f32::from_le_bytes(sample.try_into().expect("F32 sample width"));
            if !value.is_finite() {
                return Err(WaveformPcmRefusal::InvalidWaveform);
            }
            // Match Piper's signed-16 conversion and symmetrical clipping.
            let scaled = (value * 32_767.0).clamp(-32_767.0, 32_767.0) as i16;
            pcm.copy_from_slice(&scaled.to_le_bytes());
        }
        self.length = frames * 2;
        Ok(())
    }

    pub fn commit(&mut self) -> Result<(), WaveformPcmRefusal> {
        if self.length == 0 || self.committed {
            return Err(WaveformPcmRefusal::Lifecycle);
        }
        self.committed = true;
        Ok(())
    }

    /// Repeatable under backpressure. The caller advances only after the exact
    /// block has been admitted on its planned output cord.
    pub fn write_next(
        &self,
        output: &mut [u8],
    ) -> Result<Option<PcmFrameHeader>, WaveformPcmRefusal> {
        let Some(frame) = self.next_header()? else {
            return Ok(None);
        };
        let payload = frame.payload_bytes() as usize;
        let output = output
            .get_mut(..PCM_FRAME_HEADER_ENCODED_LEN + payload)
            .ok_or(WaveformPcmRefusal::Capacity)?;
        let (encoded_header, encoded_payload) = output.split_at_mut(PCM_FRAME_HEADER_ENCODED_LEN);
        encoded_header.copy_from_slice(&frame.encode());
        encoded_payload.copy_from_slice(&self.pcm[self.consumed..self.consumed + payload]);
        Ok(Some(frame))
    }

    pub fn acknowledge(&mut self, frame: PcmFrameHeader) -> Result<(), WaveformPcmRefusal> {
        if self.next_header()? != Some(frame) {
            return Err(WaveformPcmRefusal::Lifecycle);
        }
        self.next_frame += u64::from(frame.frame_count());
        self.consumed += frame.payload_bytes() as usize;
        if self.consumed == self.length {
            self.discard_phrase();
        }
        Ok(())
    }

    /// Drop unadmitted audio while preserving the clock of admitted blocks.
    pub fn discard_phrase(&mut self) {
        self.consumed = 0;
        self.length = 0;
        self.committed = false;
    }

    pub fn pending_frames(&self) -> usize {
        if self.committed {
            (self.length - self.consumed) / 2
        } else {
            0
        }
    }

    /// Absolute endpoint of the PCM already acknowledged by the consumer.
    pub fn committed_end_frame(&self) -> u64 {
        self.origin_frame + self.next_frame
    }

    pub fn is_idle(&self) -> bool {
        self.length == 0
    }

    fn next_header(&self) -> Result<Option<PcmFrameHeader>, WaveformPcmRefusal> {
        if !self.committed {
            return Ok(None);
        }
        let frames = ((self.length - self.consumed) / 2).min(usize::from(self.block_frames));
        header(
            self.sample_rate,
            self.clock,
            frames as u16,
            self.origin_frame + self.next_frame,
        )
        .map(Some)
    }
}

fn header(
    rate: u32,
    clock: u64,
    frames: u16,
    start: u64,
) -> Result<PcmFrameHeader, WaveformPcmRefusal> {
    PcmFrameHeader::new(
        PcmSampleRepresentation::Signed16LittleEndian,
        rate,
        PcmChannelLayout::Mono,
        frames,
        clock,
        start,
        false,
    )
    .map_err(|_| WaveformPcmRefusal::InvalidProfile)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_reply_gets_a_finite_budget_on_the_same_pcm_clock() {
        let mut pcm = PreparedWaveformPcm::prepare_stream_at(22_050, 7, 2, 4, 4, 10).unwrap();
        let phrase = samples(&[0.25, -0.25]);
        let mut block = [0; PCM_FRAME_HEADER_ENCODED_LEN + 4];
        for expected_end in [12, 14, 16] {
            pcm.stage(2, &phrase).unwrap();
            assert_eq!(pcm.begin_reply(4), Err(WaveformPcmRefusal::Lifecycle));
            pcm.commit().unwrap();
            let header = pcm.write_next(&mut block).unwrap().unwrap();
            pcm.acknowledge(header).unwrap();
            assert_eq!(pcm.committed_end_frame(), expected_end);
            assert_eq!(pcm.stage(2, &phrase), Err(WaveformPcmRefusal::Capacity));
            pcm.begin_reply(4).unwrap();
            assert_eq!(pcm.committed_end_frame(), expected_end);
        }
    }

    fn samples(values: &[f32]) -> Vec<u8> {
        values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect()
    }

    #[test]
    fn staged_waveform_waits_for_commit_and_retries_the_exact_block() {
        let mut pcm = PreparedWaveformPcm::prepare(22_050, 4, 2, 10).unwrap();
        let mut first = [0; PCM_FRAME_HEADER_ENCODED_LEN + 4];
        let mut retry = first;
        pcm.stage(3, &samples(&[-2.0, 0.5, 2.0])).unwrap();
        assert_eq!(pcm.write_next(&mut first).unwrap(), None);
        pcm.commit().unwrap();
        let frame = pcm.write_next(&mut first).unwrap().unwrap();
        assert_eq!(pcm.write_next(&mut retry).unwrap(), Some(frame));
        assert_eq!(first, retry);
        assert_eq!(&first[PCM_FRAME_HEADER_ENCODED_LEN..], &[1, 128, 255, 63]);
        pcm.acknowledge(frame).unwrap();
        assert_eq!(pcm.acknowledge(frame), Err(WaveformPcmRefusal::Lifecycle));
        let tail = pcm.write_next(&mut retry).unwrap().unwrap();
        assert_eq!((tail.start_frame(), tail.frame_count()), (2, 1));
        assert_eq!(
            &retry[PCM_FRAME_HEADER_ENCODED_LEN..PCM_FRAME_HEADER_ENCODED_LEN + 2],
            &[255, 127]
        );
        pcm.acknowledge(tail).unwrap();
        pcm.stage(2, &samples(&[0.0, 1.0])).unwrap();
        pcm.commit().unwrap();
        assert_eq!(
            pcm.write_next(&mut retry).unwrap().unwrap().start_frame(),
            3
        );
    }

    #[test]
    fn stream_reuses_waveform_storage_with_a_monotonic_clock() {
        let mut pcm = PreparedWaveformPcm::prepare_stream(22_050, 4, 2, 4, 8).unwrap();
        let mut output = [0; PCM_FRAME_HEADER_ENCODED_LEN + 4];
        let phrase = samples(&[0.0; 2]);
        for start in [0, 2] {
            pcm.stage(2, &phrase).unwrap();
            pcm.commit().unwrap();
            let block = pcm.write_next(&mut output).unwrap().unwrap();
            assert_eq!(block.start_frame(), start);
            pcm.acknowledge(block).unwrap();
        }
        assert_eq!(pcm.stage(2, &phrase), Err(WaveformPcmRefusal::Capacity));
    }

    #[test]
    fn bad_or_discarded_payloads_cannot_emit_or_consume_clock_budget() {
        let mut pcm = PreparedWaveformPcm::prepare(22_050, 4, 2, 4).unwrap();
        let mut output = [0; PCM_FRAME_HEADER_ENCODED_LEN + 4];
        assert_eq!(
            pcm.stage(2, &samples(&[0.25, f32::NAN])),
            Err(WaveformPcmRefusal::InvalidWaveform)
        );
        assert_eq!(pcm.commit(), Err(WaveformPcmRefusal::Lifecycle));
        assert_eq!(
            pcm.stage(3, &samples(&[0.0; 3])),
            Err(WaveformPcmRefusal::Capacity)
        );
        pcm.stage(2, &samples(&[0.0; 2])).unwrap();
        pcm.discard_phrase();
        assert_eq!(pcm.write_next(&mut output).unwrap(), None);
        pcm.stage(2, &samples(&[0.5; 2])).unwrap();
        pcm.commit().unwrap();
        let frame = pcm.write_next(&mut output).unwrap().unwrap();
        assert_eq!(frame.start_frame(), 0);
        pcm.acknowledge(frame).unwrap();
        assert_eq!(
            pcm.stage(1, &samples(&[0.0])),
            Err(WaveformPcmRefusal::Capacity)
        );
    }

    #[test]
    fn fresh_budget_can_continue_a_committed_pcm_clock() {
        let mut pcm = PreparedWaveformPcm::prepare_stream_at(22_050, 7, 1, 4, 4, 35_328).unwrap();
        let mut output = [0; PCM_FRAME_HEADER_ENCODED_LEN + 2];
        pcm.stage(2, &samples(&[0.2, 0.4])).unwrap();
        pcm.commit().unwrap();
        for frame in 35_328..35_330 {
            let header = pcm.write_next(&mut output).unwrap().unwrap();
            assert_eq!(header.start_frame(), frame);
            assert_eq!(header.clock_id(), 7);
            pcm.acknowledge(header).unwrap();
        }
        assert!(matches!(
            pcm.stage(1, &samples(&[0.1])),
            Err(WaveformPcmRefusal::Capacity)
        ));
        assert!(matches!(
            PreparedWaveformPcm::prepare_stream_at(22_050, 7, 1, 4, 4, u64::MAX),
            Err(WaveformPcmRefusal::Capacity)
        ));
    }
}
