//! Timed 48 kHz PCM16 block assembly with one admitted buffer and transactional output.
use conduit_audio::{
    PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation, PCM_FRAME_HEADER_ENCODED_LEN,
};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    Failure, FailureCode, PortId,
};
use conduit_semantic_catalog::{
    PCM16_BLOCK_MAXIMUM_BYTES, PCM16_BLOCK_MAXIMUM_FRAMES, PCM16_BLOCK_RATE_HZ,
};

const PORT: PortId = PortId(0);

#[derive(Clone, Copy)]
enum Commit {
    Sample,
    Block,
    Tail,
}

pub struct PreparedPcm16BlockBack {
    output: [u8; PCM16_BLOCK_MAXIMUM_BYTES as usize],
    block_frames: u16,
    buffered: u16,
    clock_id: u64,
    next_frame: u64,
    remaining: u64,
    staged: Option<Commit>,
    closed: bool,
}

impl PreparedPcm16BlockBack {
    pub fn prepare(
        block_frames: u16,
        clock_id: u64,
        start_frame: u64,
        maximum_frames: u64,
    ) -> Result<Self, String> {
        if !(1..=PCM16_BLOCK_MAXIMUM_FRAMES).contains(&block_frames)
            || clock_id == 0
            || !(1..=65536).contains(&maximum_frames)
            || start_frame.checked_add(maximum_frames).is_none()
        {
            return Err("invalid finite PCM16 block profile".into());
        }
        Ok(Self {
            output: [0; PCM16_BLOCK_MAXIMUM_BYTES as usize],
            block_frames,
            buffered: 0,
            clock_id,
            next_frame: start_frame,
            remaining: maximum_frames,
            staged: None,
            closed: false,
        })
    }

    fn stage_header(&mut self, count: u16) -> Result<u32, Failure> {
        let header = PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            PCM16_BLOCK_RATE_HZ,
            PcmChannelLayout::Mono,
            count,
            self.clock_id,
            self.next_frame,
            false,
        )
        .map_err(|_| invalid(1680))?;
        self.output[..PCM_FRAME_HEADER_ENCODED_LEN].copy_from_slice(&header.encode());
        Ok(output_length(count) as u32)
    }

    fn close<const N: usize>(&mut self, io: &mut StepIo<N>) -> StepOutcome {
        if self.buffered == 0 {
            return match io.consume_closed(PORT) {
                Ok(()) => StepOutcome::Complete,
                Err(_) => StepOutcome::Fail(invalid(1681)),
            };
        }
        if !io.output_ready(PORT) {
            return StepOutcome::Await;
        }
        let length = match self.stage_header(self.buffered) {
            Ok(length) => length,
            Err(failure) => return StepOutcome::Fail(failure),
        };
        if io.send_prepared(PORT, length).is_err() || io.consume_closed(PORT).is_err() {
            return StepOutcome::Fail(invalid(1682));
        }
        self.staged = Some(Commit::Tail);
        StepOutcome::Progress
    }
}

impl<const N: usize> StepBack<N> for PreparedPcm16BlockBack {
    fn step(&mut self, io: &mut StepIo<N>, inputs: &StepInputBytes<'_, N>) -> StepOutcome {
        self.staged = None;
        if self.closed {
            return StepOutcome::Complete;
        }
        if io.input_abnormal(PORT).is_some() {
            return StepOutcome::Fail(invalid(1683));
        }
        let Some(reference) = io.input(PORT) else {
            return if io.input_closed(PORT) {
                self.close(io)
            } else {
                StepOutcome::Await
            };
        };
        if self.remaining == 0 {
            return StepOutcome::Fail(Failure {
                code: FailureCode::WorkBudgetExhausted,
                detail: 1684,
            });
        }
        let count = self.buffered + 1;
        let full = count == self.block_frames;
        if full && !io.output_ready(PORT) {
            return StepOutcome::Await;
        }
        let sample = inputs
            .input(PORT)
            .filter(|bytes| bytes.len() == reference.byte_len as usize)
            .and_then(|bytes| <[u8; 4]>::try_from(bytes).ok())
            .and_then(|bytes| i16::try_from(i32::from_le_bytes(bytes)).ok());
        let Some(sample) = sample else {
            return StepOutcome::Fail(invalid(1685));
        };
        let offset = output_length(self.buffered);
        self.output[offset..offset + 2].copy_from_slice(&sample.to_le_bytes());
        if full {
            let length = match self.stage_header(count) {
                Ok(length) => length,
                Err(failure) => return StepOutcome::Fail(failure),
            };
            if io.send_prepared(PORT, length).is_err() {
                return StepOutcome::Fail(invalid(1686));
            }
        }
        if io.consume(PORT).is_err() {
            return StepOutcome::Fail(invalid(1687));
        }
        self.staged = Some(if full { Commit::Block } else { Commit::Sample });
        StepOutcome::Progress
    }

    fn prepared_output(&self, port: PortId) -> Option<&[u8]> {
        if port != PORT {
            return None;
        }
        let count = match self.staged? {
            Commit::Sample => return None,
            Commit::Block => self.block_frames,
            Commit::Tail => self.buffered,
        };
        Some(&self.output[..output_length(count)])
    }

    fn step_committed(&mut self) {
        match self.staged.take() {
            Some(Commit::Sample) => {
                self.buffered += 1;
                self.remaining -= 1;
            }
            Some(Commit::Block) => {
                self.next_frame += u64::from(self.block_frames);
                self.buffered = 0;
                self.remaining -= 1;
            }
            Some(Commit::Tail) => {
                self.next_frame += u64::from(self.buffered);
                self.buffered = 0;
                self.closed = true;
            }
            None => {}
        }
    }

    fn cancel(&mut self) {
        self.buffered = 0;
        self.staged = None;
        self.closed = true;
    }
}

const fn output_length(count: u16) -> usize {
    PCM_FRAME_HEADER_ENCODED_LEN + count as usize * 2
}

fn invalid(detail: u16) -> Failure {
    Failure {
        code: FailureCode::InvalidInput,
        detail,
    }
}
