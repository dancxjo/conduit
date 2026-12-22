//! Stage one transformed PCM block until the kernel commits its delivery.
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    Failure, FailureCode, PortId, ValueRef,
};
use conduit_semantic_catalog::{DspGainBlockRefusal, PreparedDspGainBlock, DSP_DEMAND_PCM_BYTES};

const PORT: PortId = PortId(0);

pub(super) struct DspGainBack {
    block: PreparedDspGainBlock,
    output: [u8; DSP_DEMAND_PCM_BYTES as usize],
    pending: Option<ValueRef>,
    offered: bool,
    cancelled: bool,
}

impl DspGainBack {
    pub(super) fn new(block: PreparedDspGainBlock) -> Self {
        Self {
            block,
            output: [0; DSP_DEMAND_PCM_BYTES as usize],
            pending: None,
            offered: false,
            cancelled: false,
        }
    }
}

impl<const N: usize> StepBack<N> for DspGainBack {
    fn step(&mut self, io: &mut StepIo<N>, inputs: &StepInputBytes<'_, N>) -> StepOutcome {
        self.offered = false;
        if self.cancelled {
            return StepOutcome::Complete;
        }
        if io.input_abnormal(PORT).is_some() {
            return failed(FailureCode::InvalidLifecycle, 1740);
        }
        let Some(reference) = io.input(PORT) else {
            if !io.input_closed(PORT) {
                return StepOutcome::Await;
            }
            if self.pending.is_some() || io.consume_closed(PORT).is_err() {
                return failed(FailureCode::InvalidLifecycle, 1741);
            }
            return StepOutcome::Complete;
        };
        if !io.output_ready_for(PORT, DSP_DEMAND_PCM_BYTES) {
            return StepOutcome::Await;
        }
        match self.pending {
            Some(staged) if staged != reference => {
                return failed(FailureCode::InvalidLifecycle, 1742);
            }
            Some(_) => {}
            None => {
                let Some(source) = inputs.input(PORT).filter(|source| {
                    source.len() == DSP_DEMAND_PCM_BYTES as usize
                        && reference.byte_len == DSP_DEMAND_PCM_BYTES
                }) else {
                    return failed(FailureCode::InvalidInput, 1743);
                };
                match self.block.apply(source, &mut self.output) {
                    Ok(()) => self.pending = Some(reference),
                    Err(DspGainBlockRefusal::InvalidPcm) => {
                        return failed(FailureCode::InvalidInput, 1744);
                    }
                    Err(DspGainBlockRefusal::Expression) => {
                        return failed(FailureCode::InvalidLifecycle, 1745);
                    }
                }
            }
        }
        if io.send_prepared(PORT, DSP_DEMAND_PCM_BYTES).is_err() || io.consume(PORT).is_err() {
            return failed(FailureCode::InvalidLifecycle, 1746);
        }
        self.offered = true;
        StepOutcome::Progress
    }

    fn prepared_output(&self, port: PortId) -> Option<&[u8]> {
        (port == PORT && self.offered).then_some(self.output.as_slice())
    }

    fn step_committed(&mut self) {
        if core::mem::take(&mut self.offered) {
            self.pending = None;
        }
    }

    fn cancel(&mut self) {
        self.pending = None;
        self.offered = false;
        self.cancelled = true;
    }
}

fn failed(code: FailureCode, detail: u16) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail })
}

#[cfg(test)]
mod tests;
