//! Propose a single atomic value. Only kernel commit completes the operation.
use super::{Arc, PreparedDistance, Refusal, StepBack, PORTS, PROJECTED_MAX};
use conduit_kernel::{
    scheduler::{StepInputBytes, StepIo, StepOutcome},
    Failure, FailureCode, PortId,
};

pub(super) struct DistanceBack {
    admission: Arc<PreparedDistance>,
    output: Vec<u8>,
    staged: Option<usize>,
    complete: bool,
}
impl DistanceBack {
    pub(super) fn new(admission: Arc<PreparedDistance>) -> Self {
        Self {
            admission,
            output: vec![0; PROJECTED_MAX],
            staged: None,
            complete: false,
        }
    }
}
fn fail(code: FailureCode, detail: u16) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail })
}
impl StepBack<PORTS> for DistanceBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, bytes: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        let port = PortId(0);
        if self.complete {
            return StepOutcome::Complete;
        }
        if self.staged.is_some() {
            return fail(FailureCode::InvalidLifecycle, 1);
        }
        if io.input(port).is_none() {
            return if io.input_closed(port) {
                fail(FailureCode::InvalidInput, 2)
            } else {
                StepOutcome::Await
            };
        }
        if !io.output_ready(port) {
            return StepOutcome::Await;
        }
        let Some(input) = bytes.input(port) else {
            return fail(FailureCode::InvalidInput, 3);
        };
        if io.consume_fuel(1).is_err() {
            return fail(FailureCode::WorkBudgetExhausted, 4);
        }
        let n = match self.admission.execute(input, &mut self.output) {
            Ok(n) => n,
            Err(Refusal::ForeignObservation) => return fail(FailureCode::InvalidInput, 5),
            Err(Refusal::Extent) => return fail(FailureCode::StorageExhausted, 6),
            Err(_) => return fail(FailureCode::InvalidInput, 7),
        };
        if io.consume(port).is_err() || io.send_prepared(port, n as u32).is_err() {
            return fail(FailureCode::InvalidLifecycle, 8);
        }
        self.staged = Some(n);
        StepOutcome::Progress
    }
    fn prepared_output(&self, port: PortId) -> Option<&[u8]> {
        if port != PortId(0) {
            return None;
        }
        self.staged.map(|n| &self.output[..n])
    }
    fn step_committed(&mut self) {
        if self.staged.take().is_some() {
            self.complete = true;
        }
    }
    fn cancel(&mut self) {
        self.complete = true;
        self.staged = None;
    }
}
