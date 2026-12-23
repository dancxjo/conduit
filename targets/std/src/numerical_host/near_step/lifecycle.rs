//! A single Step transaction for ordinary and observed numerical outputs.
use super::*;
impl NearQuantityBack {
    pub(super) fn step_inner<const PORTS: usize>(
        &mut self,
        io: &mut StepIo<PORTS>,
        bytes: &StepInputBytes<'_, PORTS>,
        staging: Option<&mut Vec<u8>>,
    ) -> StepOutcome {
        if self.complete {
            return StepOutcome::Complete;
        }
        if self.staged {
            return fail(NearRefusal::Lifecycle);
        }
        let Some(value) = io.input(PortId(0)) else {
            if !io.input_closed(PortId(0)) {
                return StepOutcome::Await;
            }
            if let Err(why) = io.consume_closed(PortId(0)) {
                return io_failure(why);
            }
            self.complete = true;
            return StepOutcome::Complete;
        };
        if !io.output_ready(PortId(0)) {
            return StepOutcome::Await;
        }
        if value.byte_len as usize > QUANTITY_VALUE_MAX_ENCODED_BYTES {
            return fail(NearRefusal::Input);
        }
        let Some(input) = bytes.input(PortId(0)) else {
            return fail(NearRefusal::Input);
        };
        if let Err(why) = io.consume_fuel(1) {
            return io_failure(why);
        }
        let evaluated = match staging {
            Some(buf) => self
                .evaluate_with_evidence(input, Some(buf))
                .map(|n| buf.truncate(n)),
            None => self.evaluate(input),
        };
        if let Err(why) = evaluated {
            return fail(why);
        }
        if let Err(why) = io.consume(PortId(0)) {
            return io_failure(why);
        }
        if let Err(why) = io.send_prepared(PortId(0), self.state.encoding.encoded().len() as u32) {
            return io_failure(why);
        }
        self.staged = true;
        StepOutcome::Progress
    }
}
impl<const PORTS: usize> StepBack<PORTS> for NearQuantityBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, bytes: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        self.step_inner(io, bytes, None)
    }
    fn prepared_output(&self, port: PortId) -> Option<&[u8]> {
        (self.staged && port == PortId(0)).then_some(self.state.encoding.encoded())
    }
    fn step_committed(&mut self) {
        if self.staged {
            self.complete = true;
            self.staged = false;
        }
    }
    fn cancel(&mut self) {
        self.complete = true;
        self.staged = false;
        self.cancelled = true;
    }
}
impl<const PORTS: usize> conduit_kernel::scheduler::prepared_session::ReusableStepBack<PORTS>
    for NearQuantityBack
{
    type Next = ();
    fn preflight_next(&self, _: &(), _: &dyn conduit_kernel::ValueStorage) -> bool {
        self.complete && !self.staged && !self.cancelled
    }
    fn begin_next(&mut self, _: ()) {
        self.complete = false;
    }
}
