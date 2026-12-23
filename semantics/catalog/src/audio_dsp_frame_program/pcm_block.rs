//! A bounded PCM transaction addressed by an exact render demand.
use super::{DspBlockControl, PreparedDspFrameProgram, MAXIMUM_DSP_BLOCK_FRAMES};
use alloc::vec::Vec;
use conduit_audio::{
    AudioRenderDemand, PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation,
    PCM_FRAME_HEADER_ENCODED_LEN,
};
use conduit_plot::PortableExpressionEvaluationRefusal;

#[derive(Debug, PartialEq, Eq)]
pub enum DspPcmBlockRefusal {
    InvalidProfile,
    WrongInterval,
    BudgetExhausted,
    Pending,
    Cancelled,
    Expression(PortableExpressionEvaluationRefusal),
}

/// One prepared instrument realization. The consumer commits an interval only
/// after its PCM output is accepted. Discarding or retrying a staged output
/// leaves the committed cursor and DSP state untouched.
pub struct PreparedDspPcmBlock {
    renderer: PreparedDspFrameProgram,
    state: Vec<u8>,
    output: [u8; PCM_FRAME_HEADER_ENCODED_LEN + 4 * MAXIMUM_DSP_BLOCK_FRAMES],
    layout: PcmChannelLayout,
    clock_id: u64,
    next_frame: u64,
    next_sequence: u32,
    end_frame: u64,
    staged: Option<(u64, usize)>,
    cancelled: bool,
}

impl PreparedDspPcmBlock {
    pub fn prepare_installed(
        package: &super::DspSourcePackage,
    ) -> Result<Self, alloc::string::String> {
        Self::prepare_playback(
            package,
            PreparedDspFrameProgram::prepare(package)?,
            crate::DSP_DEMAND_MAXIMUM_FRAMES,
        )
    }

    /// Offline only. One continuous frame budget across authored note boundaries.
    pub fn prepare_periodic_windows(
        package: &super::DspSourcePackage,
        windows: core::num::NonZeroU16,
    ) -> Result<Self, alloc::string::String> {
        let frames = crate::DSP_DEMAND_MAXIMUM_FRAMES
            .checked_mul(u32::from(windows.get()))
            .ok_or("DSP window budget overflow")?;
        Self::prepare_playback(
            package,
            PreparedDspFrameProgram::prepare_entry(package, "periodic-instrument-cycle")?,
            frames,
        )
    }

    fn prepare_playback(
        package: &super::DspSourcePackage,
        renderer: PreparedDspFrameProgram,
        frames: u32,
    ) -> Result<Self, alloc::string::String> {
        let seed = super::single_program(package, "periodic-instrument-playback-seed")?;
        let initial = seed
            .evaluate(&[])
            .map_err(|error| alloc::format!("prepare DSP playback state: {error:?}"))?;
        Self::prepare(
            renderer,
            &initial,
            crate::AUDIO_RENDER_CLOCK_ID,
            0,
            frames,
            PcmChannelLayout::StereoLeftRight,
        )
        .map_err(|error| alloc::format!("prepare DSP playback profile: {error:?}"))
    }

    pub fn prepare(
        renderer: PreparedDspFrameProgram,
        initial_state: &[u8],
        clock_id: u64,
        start_frame: u64,
        maximum_frames: u32,
        layout: PcmChannelLayout,
    ) -> Result<Self, DspPcmBlockRefusal> {
        let capacity = renderer.block_state.capacity();
        if initial_state.is_empty()
            || initial_state.len() > capacity
            || clock_id == 0
            || maximum_frames == 0
        {
            return Err(DspPcmBlockRefusal::InvalidProfile);
        }
        let canonical = conduit_core::validate_canonical_structured_value(initial_state)
            .map_err(|_| DspPcmBlockRefusal::InvalidProfile)?;
        if canonical.type_bytes() != renderer.state_type.as_slice() {
            return Err(DspPcmBlockRefusal::InvalidProfile);
        }
        let end_frame = start_frame
            .checked_add(u64::from(maximum_frames))
            .ok_or(DspPcmBlockRefusal::InvalidProfile)?;
        let mut state = Vec::with_capacity(capacity);
        state.extend_from_slice(initial_state);
        Ok(Self {
            renderer,
            state,
            output: [0; PCM_FRAME_HEADER_ENCODED_LEN + 4 * MAXIMUM_DSP_BLOCK_FRAMES],
            layout,
            clock_id,
            next_frame: start_frame,
            next_sequence: 0,
            end_frame,
            staged: None,
            cancelled: false,
        })
    }

    pub fn stage(
        &mut self,
        demand: AudioRenderDemand,
        controls: &[DspBlockControl<'_>],
    ) -> Result<&[u8], DspPcmBlockRefusal> {
        if self.cancelled {
            return Err(DspPcmBlockRefusal::Cancelled);
        }
        if self.staged.is_some() {
            return Err(DspPcmBlockRefusal::Pending);
        }
        let frames = usize::from(demand.frame_count);
        if demand.clock_id != self.clock_id
            || demand.start_frame != self.next_frame
            || demand.sequence != self.next_sequence
            || !(1..=MAXIMUM_DSP_BLOCK_FRAMES).contains(&frames)
        {
            return Err(DspPcmBlockRefusal::WrongInterval);
        }
        let end = demand
            .start_frame
            .checked_add(u64::from(demand.frame_count))
            .filter(|end| *end <= self.end_frame)
            .ok_or(DspPcmBlockRefusal::BudgetExhausted)?;
        let header = PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            crate::PCM16_BLOCK_RATE_HZ,
            self.layout,
            demand.frame_count,
            self.clock_id,
            self.next_frame,
            false,
        )
        .map_err(|_| DspPcmBlockRefusal::InvalidProfile)?;

        let mut samples = [0_i16; MAXIMUM_DSP_BLOCK_FRAMES];
        self.renderer
            .render_controlled_block(&self.state, controls, &mut samples[..frames])
            .map_err(DspPcmBlockRefusal::Expression)?;
        let stride = 2 * usize::from(self.layout.channels());
        let length = PCM_FRAME_HEADER_ENCODED_LEN + frames * stride;
        self.output[..PCM_FRAME_HEADER_ENCODED_LEN].copy_from_slice(&header.encode());
        for (sample, frame) in samples[..frames]
            .iter()
            .zip(self.output[PCM_FRAME_HEADER_ENCODED_LEN..length].chunks_exact_mut(stride))
        {
            let bytes = sample.to_le_bytes();
            for channel in frame.as_chunks_mut::<2>().0 {
                *channel = bytes;
            }
        }
        self.staged = Some((end, length));
        Ok(&self.output[..length])
    }

    pub fn pending_pcm(&self) -> Option<&[u8]> {
        self.staged.map(|(_, length)| &self.output[..length])
    }

    pub fn commit(&mut self) -> bool {
        let Some((end, _)) = self.staged.take() else {
            return false;
        };
        core::mem::swap(&mut self.state, &mut self.renderer.block_state);
        self.next_frame = end;
        self.next_sequence += 1;
        true
    }

    pub fn discard(&mut self) {
        self.staged = None;
    }

    pub fn cancel(&mut self) {
        self.discard();
        self.cancelled = true;
    }
}
