//! One prepared DSP block per admitted render interval.
use conduit_audio::AudioRenderDemand;
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    Failure, FailureCode, PortId,
};
use conduit_semantic_catalog::{DspPcmBlockRefusal, PreparedDspPcmBlock};

const PORT: PortId = PortId(0);

pub struct PreparedDspDemandBack {
    block: PreparedDspPcmBlock,
    pending: Option<AudioRenderDemand>,
    frames: u16,
    offered: bool,
    cancelled: bool,
}

impl PreparedDspDemandBack {
    pub fn new(block: PreparedDspPcmBlock, frames: u16) -> Result<Self, &'static str> {
        if !(1..=conduit_semantic_catalog::MAXIMUM_DSP_BLOCK_FRAMES).contains(&usize::from(frames))
        {
            return Err("invalid fixed DSP demand block size");
        }
        Ok(Self {
            block,
            pending: None,
            frames,
            offered: false,
            cancelled: false,
        })
    }
}

impl<const N: usize> StepBack<N> for PreparedDspDemandBack {
    fn step(&mut self, io: &mut StepIo<N>, inputs: &StepInputBytes<'_, N>) -> StepOutcome {
        self.offered = false;
        if self.cancelled {
            return StepOutcome::Complete;
        }
        if io.input_abnormal(PORT).is_some() {
            return failed(FailureCode::InvalidLifecycle, 1710);
        }
        let Some(reference) = io.input(PORT) else {
            if !io.input_closed(PORT) {
                return StepOutcome::Await;
            }
            if self.pending.is_some() {
                return failed(FailureCode::InvalidLifecycle, 1711);
            }
            return match io.consume_closed(PORT) {
                Ok(()) => StepOutcome::Complete,
                _ => failed(FailureCode::InvalidLifecycle, 1711),
            };
        };
        if !io.output_ready(PORT) {
            return StepOutcome::Await;
        }
        let Some(demand) = inputs
            .input(PORT)
            .filter(|bytes| bytes.len() == reference.byte_len as usize)
            .and_then(|bytes| AudioRenderDemand::decode(bytes).ok())
            .filter(|demand| demand.frame_count == self.frames)
        else {
            return failed(FailureCode::InvalidInput, 1712);
        };
        let length = match self.pending {
            Some(pending) if pending == demand => {
                let Some(bytes) = self.block.pending_pcm() else {
                    return failed(FailureCode::InvalidLifecycle, 1713);
                };
                bytes.len()
            }
            Some(_) => return failed(FailureCode::InvalidLifecycle, 1714),
            None => match self.block.stage(demand, &[]) {
                Ok(bytes) => {
                    self.pending = Some(demand);
                    bytes.len()
                }
                Err(DspPcmBlockRefusal::BudgetExhausted) => {
                    return failed(FailureCode::WorkBudgetExhausted, 1715)
                }
                Err(DspPcmBlockRefusal::Pending | DspPcmBlockRefusal::Cancelled) => {
                    return failed(FailureCode::InvalidLifecycle, 1716)
                }
                Err(_) => return failed(FailureCode::InvalidInput, 1717),
            },
        };
        if !io.output_ready_for(PORT, length as u32) {
            return StepOutcome::Await;
        }
        if io.send_prepared(PORT, length as u32).is_err() || io.consume(PORT).is_err() {
            return failed(FailureCode::InvalidLifecycle, 1718);
        }
        self.offered = true;
        StepOutcome::Progress
    }

    fn prepared_output(&self, port: PortId) -> Option<&[u8]> {
        if port == PORT && self.offered {
            self.block.pending_pcm()
        } else {
            None
        }
    }

    fn step_committed(&mut self) {
        if core::mem::take(&mut self.offered) {
            self.pending = None;
            self.block.commit();
        }
    }

    fn cancel(&mut self) {
        self.pending = None;
        self.offered = false;
        self.block.cancel();
        self.cancelled = true;
    }
}

fn failed(code: FailureCode, detail: u16) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail })
}
