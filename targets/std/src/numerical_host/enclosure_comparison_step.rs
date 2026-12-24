//! One comparison over two enclosures and their independently routed sources.
use conduit_core::{
    EnclosureComparison as Outcome, EnclosureComparisonInput, EnclosureComparisonRefusal,
    ExactNumericRefusal, ExactNumericWork, MathematicalEnclosureEvidenceRefusal,
    MathematicalEnclosureRefusal, PreparedEnclosureComparison,
};
use conduit_kernel::{
    scheduler::{SchedulerError, StepBack, StepInputBytes, StepIo, StepOutcome},
    Failure, FailureCode, PortId,
};

const LEFT: PortId = PortId(0);
const LEFT_SOURCE: PortId = PortId(1);
const RIGHT: PortId = PortId(2);
const RIGHT_SOURCE: PortId = PortId(3);
const OUTPUT: PortId = PortId(0);
const INPUTS: [PortId; 4] = [LEFT, LEFT_SOURCE, RIGHT, RIGHT_SOURCE];

pub struct EnclosureComparisonBack {
    comparator: Box<PreparedEnclosureComparison>,
    outputs: [Vec<u8>; 7],
    maximum_work: u64,
    maximum_output_bytes: u32,
    staged: Option<usize>,
    complete: bool,
}

impl EnclosureComparisonBack {
    /// Output frames use the selected result Type in the order returned by
    /// `outcome_index`. Their byte ceilings and the comparator are prepared.
    pub fn new(
        comparator: PreparedEnclosureComparison,
        outputs: [Vec<u8>; 7],
        maximum_work: u64,
        maximum_output_bytes: u32,
        maximum_retained_bytes: usize,
    ) -> Result<Self, &'static str> {
        if maximum_work == 0
            || outputs
                .iter()
                .any(|output| output.is_empty() || output.len() > maximum_output_bytes as usize)
        {
            return Err("invalid enclosure comparison extent or work grant");
        }
        // Every admitted alternative fits after this conservative readiness
        // check. The property ceiling need not be filled merely to emit it.
        let maximum_output_bytes = outputs.iter().map(Vec::len).max().unwrap() as u32;
        let back = Self {
            comparator: Box::new(comparator),
            outputs,
            maximum_work,
            maximum_output_bytes,
            staged: None,
            complete: false,
        };
        if back.retained_capacity_bytes() > maximum_retained_bytes {
            return Err("enclosure comparison exceeds retained backing grant");
        }
        Ok(back)
    }

    pub fn retained_capacity_bytes(&self) -> usize {
        core::mem::size_of::<Self>()
            + self.comparator.retained_payload_bytes()
            + self.outputs.iter().map(Vec::capacity).sum::<usize>()
    }
}

impl<const PORTS: usize> StepBack<PORTS> for EnclosureComparisonBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, bytes: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if self.complete {
            return StepOutcome::Complete;
        }
        if self.staged.is_some() {
            return fail(FailureCode::InvalidLifecycle, 0);
        }
        if let Some(closed) = INPUTS
            .iter()
            .copied()
            .find(|&port| io.input(port).is_none() && io.input_closed(port))
        {
            return match io.consume_closed(closed) {
                Ok(()) => StepOutcome::Complete,
                Err(error) => io_failure(error),
            };
        }
        let [Some(left), Some(left_source), Some(right), Some(right_source)] =
            INPUTS.map(|p| bytes.input(p))
        else {
            return StepOutcome::Await;
        };
        if !io.output_ready_for(OUTPUT, self.maximum_output_bytes) {
            return StepOutcome::Await;
        }
        if let Err(error) = io.consume_fuel(1) {
            return io_failure(error);
        }
        let outcome = match self.comparator.compare(
            EnclosureComparisonInput {
                envelope: left,
                expected_source: left_source,
            },
            EnclosureComparisonInput {
                envelope: right,
                expected_source: right_source,
            },
            &mut ExactNumericWork::new(self.maximum_work),
        ) {
            Ok(outcome) => outcome,
            Err(refusal) => return comparison_failure(refusal),
        };
        let staged = outcome_index(outcome);
        for input in INPUTS {
            if let Err(error) = io.consume(input) {
                return io_failure(error);
            }
        }
        if let Err(error) = io.send_prepared(OUTPUT, self.outputs[staged].len() as u32) {
            return io_failure(error);
        }
        self.staged = Some(staged);
        StepOutcome::Progress
    }

    fn prepared_output(&self, port: PortId) -> Option<&[u8]> {
        if port != OUTPUT {
            return None;
        }
        self.staged.map(|index| self.outputs[index].as_slice())
    }

    fn step_committed(&mut self) {
        if self.staged.take().is_some() {
            self.complete = true;
        }
    }

    fn cancel(&mut self) {
        self.staged = None;
        self.complete = true;
    }
}

pub const fn outcome_index(outcome: Outcome) -> usize {
    match outcome {
        Outcome::IdenticalSourceBytes => 0,
        Outcome::DifferentSourceBytes => 1,
        Outcome::ProvedEqual => 2,
        Outcome::ProvedDifferent => 3,
        Outcome::WithinTolerance => 4,
        Outcome::OutsideTolerance => 5,
        Outcome::Indeterminate => 6,
    }
}

fn comparison_failure(refusal: EnclosureComparisonRefusal) -> StepOutcome {
    use EnclosureComparisonRefusal as C;
    use MathematicalEnclosureEvidenceRefusal as E;
    use MathematicalEnclosureRefusal as R;
    let (code, detail) = match refusal {
        C::Numeric(ExactNumericRefusal::WorkLimit)
        | C::Arithmetic(R::Numeric(ExactNumericRefusal::WorkLimit))
        | C::Left(
            E::Numeric(ExactNumericRefusal::WorkLimit)
            | E::Enclosure(R::Numeric(ExactNumericRefusal::WorkLimit)),
        )
        | C::Right(
            E::Numeric(ExactNumericRefusal::WorkLimit)
            | E::Enclosure(R::Numeric(ExactNumericRefusal::WorkLimit)),
        ) => (FailureCode::WorkBudgetExhausted, 1),
        C::CorrelationMismatch => (FailureCode::InvalidInput, 2),
        C::UnsupportedSymbolicEnclosure => (FailureCode::InvalidInput, 3),
        C::Left(E::InsufficientTolerance) => (FailureCode::InvalidInput, 4),
        C::Right(E::InsufficientTolerance) => (FailureCode::InvalidInput, 5),
        C::Left(E::Enclosure(R::SourceMismatch)) => (FailureCode::InvalidInput, 6),
        C::Right(E::Enclosure(R::SourceMismatch)) => (FailureCode::InvalidInput, 7),
        C::Left(E::PolicyMismatch) => (FailureCode::InvalidInput, 8),
        C::Right(E::PolicyMismatch) => (FailureCode::InvalidInput, 9),
        C::InvalidPolicy => (FailureCode::InvalidLifecycle, 10),
        C::Left(_) => (FailureCode::InvalidInput, 11),
        C::Right(_) => (FailureCode::InvalidInput, 12),
        C::Arithmetic(_) | C::Numeric(_) => (FailureCode::InvalidInput, 13),
    };
    fail(code, detail)
}

fn io_failure(error: SchedulerError) -> StepOutcome {
    if error == SchedulerError::StepFuelExceeded {
        fail(FailureCode::WorkBudgetExhausted, 1)
    } else {
        fail(FailureCode::StorageExhausted, 14)
    }
}

fn fail(code: FailureCode, detail: u16) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail })
}
