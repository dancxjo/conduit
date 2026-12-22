//! Shared installed completion for a selected Ryan speech session.
use super::{InstalledBack, InstalledScheduler};
use crate::native_model_backing::speech_stream::{PreparedRyanStream, RyanStreamFailure};
use conduit_kernel::{
    scheduler::HostCallRequest, BoundedValueRef, Failure, FailureCode, HostCallDisposition,
    HostCallOutcome, NodeId,
};
use conduit_plan_lowering::lowering::LoweredHostCall;

pub(super) type Sessions = Vec<(NodeId, PreparedRyanStream)>;

pub(super) fn complete(
    operation: &LoweredHostCall,
    request: HostCallRequest,
    scheduler: &mut InstalledScheduler,
    sessions: &mut Sessions,
    cancelled: impl Fn() -> bool,
) -> Result<(), String> {
    if operation.node != request.node
        || operation.call != request.call
        || !matches!(
            scheduler.drivers().get(usize::from(request.node.0)),
            Some(InstalledBack::SpeechSynthesis(_))
        )
    {
        return Err("Body Ryan request differs from its planned speech Back".into());
    }
    let input = scheduler
        .host_value(request.input.value)
        .map_err(|error| format!("read Body Ryan input: {error:?}"))?;
    if request.input.admitted_bytes != operation.binding.maximum_input_bytes
        && !(request.input.admitted_bytes == 1 && input == [0])
    {
        return Err("Body Ryan request differs from its planned input extent".into());
    }
    let (_, session) = sessions
        .iter_mut()
        .find(|(node, _)| *node == request.node)
        .ok_or("Body Ryan request has no selected session")?;
    let outcome = match session.next(input, cancelled) {
        Ok(block) => HostCallOutcome {
            disposition: HostCallDisposition::Completed,
            output: block
                .map(|bytes| {
                    let value = scheduler
                        .store_host_value(bytes)
                        .map_err(|error| format!("store Body Ryan PCM: {error:?}"))?;
                    BoundedValueRef::new(value, operation.binding.maximum_output_bytes)
                        .map_err(|error| format!("bound Body Ryan PCM: {error:?}"))
                })
                .transpose()?,
            failure: None,
        },
        Err(error) => {
            use crate::native_model_backing::NativeBackingRefusal as Refusal;
            let (disposition, code, detail) = match error {
                RyanStreamFailure::Cancelled => {
                    (HostCallDisposition::Cancelled, FailureCode::Cancelled, 0)
                }
                RyanStreamFailure::InvalidInput
                | RyanStreamFailure::Provider(Refusal::InvalidInput) => {
                    (HostCallDisposition::Failed, FailureCode::InvalidInput, 0)
                }
                RyanStreamFailure::SegmentLimit => (
                    HostCallDisposition::Failed,
                    FailureCode::WorkBudgetExhausted,
                    1,
                ),
                RyanStreamFailure::FrameLimit => (
                    HostCallDisposition::Failed,
                    FailureCode::WorkBudgetExhausted,
                    2,
                ),
                RyanStreamFailure::Provider(Refusal::Capacity) => (
                    HostCallDisposition::Failed,
                    FailureCode::WorkBudgetExhausted,
                    3,
                ),
                RyanStreamFailure::TimedOut => {
                    (HostCallDisposition::Failed, FailureCode::HostCallFailed, 1)
                }
                RyanStreamFailure::Provider(Refusal::ExecutionBoundary) => {
                    (HostCallDisposition::Failed, FailureCode::HostCallFailed, 2)
                }
                RyanStreamFailure::Provider(Refusal::ProviderLost) => {
                    (HostCallDisposition::Failed, FailureCode::HostCallFailed, 3)
                }
                _ => (HostCallDisposition::Failed, FailureCode::HostCallFailed, 0),
            };
            HostCallOutcome {
                disposition,
                output: None,
                failure: Some(Failure { code, detail }),
            }
        }
    };
    scheduler
        .complete_host_call(request.node, request.request, outcome)
        .map_err(|error| format!("complete Body Ryan speech: {error:?}"))
}
