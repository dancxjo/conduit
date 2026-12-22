//! Parent scheduler adapter for an exact finite local Value Fold.
use crate::{BoundedFoldActivationHost, BoundedFoldAdmission, BoundedFoldState};
use alloc::{string::String, vec::Vec};
use conduit_core::{ActivePlayId, PlannedFoldActivation, ValuePayload};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    Failure, FailureCode, PortId,
};

#[derive(Clone, Copy, Default)]
enum Transaction {
    #[default]
    None,
    Item,
    Close,
    Output,
}

pub struct KernelFoldBack {
    fold: BoundedFoldActivationHost,
    input: ValuePayload,
    output: ValuePayload,
    staged: Transaction,
    parent_bound: bool,
    final_buffered: bool,
    output_sent: bool,
    fault: Option<Failure>,
    remaining_steps: u32,
}

impl KernelFoldBack {
    /// The child pool has already been admitted against this activation.
    /// Reserve the adapter's copy buffers and subordinate step bound before Play.
    pub fn prepare(
        fold: BoundedFoldActivationHost,
        planned: &PlannedFoldActivation,
        maximum_child_steps: u32,
    ) -> Result<Self, String> {
        if !fold.is_fresh_for(planned)
            || maximum_child_steps == 0
            || planned.item_input.abnormal_kind.is_some()
            || planned.output.abnormal_kind.is_some()
            || planned.selected_plan.fragments.len() != 1
            || !planned.selected_plan.activations.is_empty()
            || planned
                .selected_plan
                .fragments
                .iter()
                .flat_map(|part| &part.placements)
                .any(|gear| {
                    !gear.host_calls.is_empty()
                        || !gear.resources.is_empty()
                        || !gear.authority.is_empty()
                })
        {
            return Err("kernel Fold needs fresh local Value children and finite work".into());
        }
        Ok(Self {
            fold,
            input: ValuePayload {
                value_kind: planned.item_input.value_kind.clone(),
                encoded: Vec::with_capacity(planned.retained_item_bytes as usize),
            },
            output: ValuePayload {
                value_kind: planned.output.value_kind.clone(),
                encoded: Vec::with_capacity(planned.retained_accumulator_bytes as usize),
            },
            staged: Transaction::None,
            parent_bound: false,
            final_buffered: false,
            output_sent: false,
            fault: None,
            remaining_steps: maximum_child_steps,
        })
    }

    pub fn bind_parent_play(&mut self, parent: &ActivePlayId) -> Result<(), String> {
        if self.parent_bound || self.fault.is_some() {
            return Err("kernel Fold already bound or cancelled".into());
        }
        self.fold
            .bind_parent_play(parent)
            .map_err(|error| alloc::format!("Fold parent binding: {error:?}"))?;
        self.parent_bound = true;
        Ok(())
    }

    pub fn allocation_capacity(&self) -> usize {
        self.input.encoded.capacity() + self.output.encoded.capacity()
    }
}

impl<const PORTS: usize> StepBack<PORTS> for KernelFoldBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, inputs: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        // A discarded parent transaction leaves the candidate buffers unused.
        self.staged = Transaction::None;
        if let Some(failure) = self.fault {
            return StepOutcome::Fail(failure);
        }
        if !self.parent_bound {
            return StepOutcome::Fail(failure(FailureCode::InvalidLifecycle, 18));
        }
        if self.output_sent {
            return StepOutcome::Complete;
        }
        let port = PortId(0);
        if io.input_abnormal(port).is_some() {
            return StepOutcome::Fail(failure(FailureCode::InvalidInput, 1));
        }
        if self.final_buffered || self.fold.state() == &BoundedFoldState::FinalReady {
            if !io.output_ready(port) {
                return StepOutcome::Await;
            }
            if !self.final_buffered {
                if !matches!(self.fold.final_value_into(&mut self.output), Ok(true)) {
                    return StepOutcome::Fail(failure(FailureCode::InvalidLifecycle, 2));
                }
                self.final_buffered = true;
            }
            if io
                .send_prepared(port, self.output.encoded.len() as u32)
                .is_err()
            {
                return StepOutcome::Fail(failure(FailureCode::InvalidPort, 3));
            }
            self.staged = Transaction::Output;
            return StepOutcome::Progress;
        }
        match self.fold.state() {
            BoundedFoldState::Idle => {
                if let Some(reference) = io.input(port) {
                    if !self.fold.has_item_budget() {
                        return StepOutcome::Fail(failure(FailureCode::WorkBudgetExhausted, 13));
                    }

                    let Some(bytes) = inputs.input(port) else {
                        return StepOutcome::Fail(failure(FailureCode::InvalidInput, 4));
                    };
                    if bytes.len() != reference.byte_len as usize
                        || bytes.len() > self.input.encoded.capacity()
                    {
                        return StepOutcome::Fail(failure(FailureCode::InvalidInput, 5));
                    }
                    if io.consume(port).is_err() {
                        return StepOutcome::Fail(failure(FailureCode::InvalidPort, 6));
                    }
                    self.input.encoded.clear();
                    self.input.encoded.extend_from_slice(bytes);
                    self.staged = Transaction::Item;
                    StepOutcome::Progress
                } else if io.input_closed(port) {
                    if io.consume_closed(port).is_err() {
                        return StepOutcome::Fail(failure(FailureCode::InvalidPort, 7));
                    }
                    self.staged = Transaction::Close;
                    StepOutcome::Progress
                } else {
                    StepOutcome::Await
                }
            }
            BoundedFoldState::Active => {
                let Some(remaining) = self.remaining_steps.checked_sub(1) else {
                    return StepOutcome::Fail(failure(FailureCode::WorkBudgetExhausted, 8));
                };
                self.remaining_steps = remaining;
                if self.fold.step().is_err() {
                    return StepOutcome::Fail(failure(FailureCode::InvalidLifecycle, 9));
                }
                if self.fold.next_host_request().is_some() {
                    return StepOutcome::Fail(failure(FailureCode::HostCallDenied, 10));
                }
                io.exhaust_fuel();
                StepOutcome::Yield
            }
            BoundedFoldState::Cancelled => StepOutcome::Fail(failure(FailureCode::Cancelled, 11)),
            _ => StepOutcome::Fail(failure(FailureCode::InvalidLifecycle, 12)),
        }
    }

    fn prepared_output(&self, port: PortId) -> Option<&[u8]> {
        (port == PortId(0) && matches!(self.staged, Transaction::Output))
            .then_some(self.output.encoded.as_slice())
    }

    fn step_committed(&mut self) {
        self.fault = match core::mem::take(&mut self.staged) {
            Transaction::None => self.fault,
            Transaction::Item => match self.fold.admit(&self.input) {
                Ok(BoundedFoldAdmission::Accepted) => None,
                Ok(BoundedFoldAdmission::MaximumItemsExceeded { .. }) => {
                    Some(failure(FailureCode::WorkBudgetExhausted, 13))
                }
                _ => Some(failure(FailureCode::InvalidLifecycle, 14)),
            },
            Transaction::Close => self
                .fold
                .close_input()
                .err()
                .map(|_| failure(FailureCode::InvalidLifecycle, 15)),
            Transaction::Output => {
                self.output_sent = true;
                None
            }
        };
    }

    fn cancel(&mut self) {
        self.staged = Transaction::None;
        self.final_buffered = false;
        self.fault = Some(if self.fold.cancel().is_ok() {
            failure(FailureCode::Cancelled, 16)
        } else {
            failure(FailureCode::InvalidLifecycle, 17)
        });
    }
}

fn failure(code: FailureCode, detail: u16) -> Failure {
    Failure { code, detail }
}
