//! One exact bounded Host Call, using the production kernel lifecycle.

use crate::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    BoundedValueRef, Failure, FailureCode, HostCallDisposition, HostCallId, PortId, RequestId,
};

pub struct HostCallBack {
    maximum_input_bytes: u32,
    pending: Option<RequestId>,
    next_request: u32,
    maximum_requests: Option<u32>,
}

impl<const PORTS: usize> StepBack<PORTS> for HostCallBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if let Some((request, outcome)) = io.host_completion() {
            if self.pending != Some(request) {
                return failure(FailureCode::InvalidLifecycle, 181);
            }
            match (outcome.disposition, outcome.output, outcome.failure) {
                (HostCallDisposition::Completed, Some(output), None) => {
                    if !io.output_ready_for(PortId(0), output.value.byte_len) {
                        return StepOutcome::Await;
                    }
                    io.consume_host_completion()
                        .expect("observed bounded Host Call completion");
                    io.send(PortId(0), output.value)
                        .expect("ready bounded Host Call output");
                    self.pending = None;
                    return StepOutcome::Progress;
                }
                (HostCallDisposition::Cancelled, _, _) => {
                    return failure(FailureCode::Cancelled, 0)
                }
                (
                    HostCallDisposition::Failed | HostCallDisposition::Denied,
                    None,
                    Some(failure),
                ) => {
                    self.pending = None;
                    return StepOutcome::Fail(failure);
                }
                _ => return failure(FailureCode::InvalidLifecycle, 182),
            }
        }
        if self.pending.is_some() {
            return StepOutcome::Await;
        }
        if let Some(value) = io.input(PortId(0)) {
            if self.maximum_requests == Some(self.next_request) {
                return failure(FailureCode::WorkBudgetExhausted, 183);
            }
            let Ok(input) = BoundedValueRef::new(value, self.maximum_input_bytes) else {
                return failure(FailureCode::InvalidInput, 184);
            };
            let request = RequestId(self.next_request);
            let Some(next_request) = self.next_request.checked_add(1) else {
                return failure(FailureCode::StorageExhausted, 185);
            };
            io.consume(PortId(0))
                .expect("present bounded Host Call input");
            io.request_host_call(request, HostCallId(0), input)
                .expect("bounded Host Call request");
            self.next_request = next_request;
            self.pending = Some(request);
            return StepOutcome::Progress;
        }
        if io.input_closed(PortId(0)) {
            io.consume_closed(PortId(0))
                .expect("observed bounded Host Call input closure");
            return StepOutcome::Complete;
        }
        StepOutcome::Await
    }

    fn cancel(&mut self) {
        self.pending = None;
    }
}

impl HostCallBack {
    pub const fn new(maximum_input_bytes: u32) -> Self {
        Self {
            maximum_input_bytes,
            pending: None,
            next_request: 0,
            maximum_requests: None,
        }
    }

    pub const fn bounded(maximum_input_bytes: u32, maximum_requests: u32) -> Self {
        Self {
            maximum_input_bytes,
            pending: None,
            next_request: 0,
            maximum_requests: Some(maximum_requests),
        }
    }
}

const fn failure(code: FailureCode, detail: u16) -> StepOutcome {
    StepOutcome::Fail(Failure { code, detail })
}

#[cfg(feature = "alloc")]
impl<const PORTS: usize> super::prepared_session::ReusableStepBack<PORTS> for HostCallBack {
    type Next = ();
    fn preflight_next(&self, _: &(), _: &dyn crate::ValueStorage) -> bool {
        self.pending.is_none()
            && self.next_request < u32::MAX
            && self.maximum_requests != Some(self.next_request)
    }
    fn begin_next(&mut self, _: ()) {
        // Input closure is scheduler-owned. Keep consumed request generations;
        // old completions must remain stale across the invocation boundary.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HostCallOutcome, ValueRef};

    #[test]
    fn queued_input_waits_for_pending_call() {
        let mut back = HostCallBack::new(16);
        let first = RequestId(0);
        back.pending = Some(first);
        back.next_request = 1;
        let queued = ValueRef {
            slot: 2,
            generation: 1,
            byte_len: 8,
        };
        let bytes = StepInputBytes::single_source();
        let mut waiting = StepIo::test_frame([Some(queued)], [false], [Some(16)], None, 8);
        assert_eq!(back.step(&mut waiting, &bytes), StepOutcome::Await);
        assert_eq!(back.pending, Some(first));
        assert_eq!(back.next_request, 1);

        let completed = ValueRef { slot: 1, ..queued };
        let completion = HostCallOutcome {
            disposition: HostCallDisposition::Completed,
            output: Some(BoundedValueRef::new(completed, 16).unwrap()),
            failure: None,
        };
        let mut ready = StepIo::test_frame(
            [Some(queued)],
            [false],
            [Some(16)],
            Some((first, completion)),
            8,
        );
        assert_eq!(back.step(&mut ready, &bytes), StepOutcome::Progress);
        assert_eq!(ready.test_output(PortId(0)), Some(completed));
        assert!(ready.test_host_completion_consumed());

        let mut next = StepIo::test_frame([Some(queued)], [false], [Some(16)], None, 8);
        assert_eq!(back.step(&mut next, &bytes), StepOutcome::Progress);
        assert_eq!(back.pending, Some(RequestId(1)));
        assert_eq!(back.next_request, 2);
    }

    #[test]
    fn bounded_flow_can_close_at_budget_but_refuses_an_additional_request() {
        let mut back = HostCallBack::bounded(16, 2);
        back.next_request = 2;
        let queued = ValueRef {
            slot: 2,
            generation: 1,
            byte_len: 8,
        };
        let bytes = StepInputBytes::single_source();
        let mut extra = StepIo::test_frame([Some(queued)], [false], [Some(16)], None, 8);
        assert_eq!(
            back.step(&mut extra, &bytes),
            failure(FailureCode::WorkBudgetExhausted, 183)
        );
        assert!(!extra.test_consumed(PortId(0)));
        assert!(extra.test_host_request().is_none());

        let mut closed = StepIo::test_frame([None], [true], [Some(16)], None, 8);
        assert_eq!(back.step(&mut closed, &bytes), StepOutcome::Complete);
        assert!(closed.test_consumed_closed(PortId(0)));
    }

    #[test]
    fn host_completion_waits_for_full_output_byte_credit() {
        let mut back = HostCallBack::new(16);
        let request = RequestId(7);
        back.pending = Some(request);
        let value = ValueRef {
            slot: 1,
            generation: 1,
            byte_len: 16,
        };
        let completion = Some((
            request,
            HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output: Some(BoundedValueRef::new(value, 16).unwrap()),
                failure: None,
            },
        ));
        let bytes = StepInputBytes::single_source();
        let mut short = StepIo::test_frame([None], [false], [Some(15)], completion, 8);
        assert_eq!(back.step(&mut short, &bytes), StepOutcome::Await);
        assert_eq!(short.test_output(PortId(0)), None);
        assert!(!short.test_host_completion_consumed());
        assert_eq!(back.pending, Some(request));

        let mut enough = StepIo::test_frame([None], [false], [Some(16)], completion, 8);
        assert_eq!(back.step(&mut enough, &bytes), StepOutcome::Progress);
        assert_eq!(enough.test_output(PortId(0)), Some(value));
        assert!(enough.test_host_completion_consumed());
        assert_eq!(back.pending, None);
    }
}

#[cfg(all(test, feature = "alloc"))]
mod reuse_tests {
    use super::*;
    use crate::scheduler::prepared_session::ReusableStepBack;
    #[test]
    fn rearm_preserves_request_generation_and_refuses_pending_or_exhausted() {
        let values = crate::FixedValueStore::<1, 8>::new(8).unwrap();
        let mut back = HostCallBack::new(8);
        back.next_request = 17;
        assert!(<HostCallBack as ReusableStepBack<1>>::preflight_next(
            &back,
            &(),
            &values
        ));
        <HostCallBack as ReusableStepBack<1>>::begin_next(&mut back, ());
        assert_eq!(back.next_request, 17);
        back.pending = Some(RequestId(16));
        assert!(!<HostCallBack as ReusableStepBack<1>>::preflight_next(
            &back,
            &(),
            &values
        ));
        back.pending = None;
        back.next_request = u32::MAX;
        assert!(!<HostCallBack as ReusableStepBack<1>>::preflight_next(
            &back,
            &(),
            &values
        ));
    }
}
