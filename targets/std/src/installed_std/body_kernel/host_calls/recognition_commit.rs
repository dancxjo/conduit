//! Body dispatch of the existing Tongues recognition result and commit adapters.
use super::*;
use crate::installed_std::recognized_turn_commit_back::RecognizedTurnCommitHost;
use conduit_kernel::NodeId;
use conduit_std_offers::{RECOGNIZED_TURN_COMMIT_OPERATION, SPEECH_RESULT_TO_EVENT_OPERATION};

pub(in crate::installed_std::body_kernel) type Commits = Vec<(NodeId, RecognizedTurnCommitHost)>;

pub(in crate::installed_std::body_kernel) fn supports(operation: &LoweredHostCall) -> bool {
    let (target, input, output) = match operation.contract_id.as_str() {
        SPEECH_RESULT_TO_EVENT_OPERATION => (
            conduit_tongues::SPEECH_RESULT_TO_EVENT_STREAM_KIND,
            conduit_tongues::MAXIMUM_RECOGNITION_RESULT_BYTES,
            conduit_tongues::MAXIMUM_RECOGNITION_EVENT_BYTES,
        ),
        RECOGNIZED_TURN_COMMIT_OPERATION => (
            conduit_tongues::CHAT_MESSAGE_VALUE_KIND,
            conduit_tongues::MAXIMUM_RECOGNITION_EVENT_BYTES,
            conduit_tongues::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES,
        ),
        _ => return false,
    };
    operation.maximum_in_flight == 1
        && operation
            .target_kind
            .as_ref()
            .is_some_and(|kind| kind.as_str() == target)
        && operation.binding.maximum_input_bytes == input as u32
        && operation.binding.maximum_output_bytes == output as u32
}

pub(in crate::installed_std::body_kernel) fn prepare(operations: &[LoweredHostCall]) -> Commits {
    operations
        .iter()
        .filter(|op| op.contract_id.as_str() == RECOGNIZED_TURN_COMMIT_OPERATION && supports(op))
        .map(|op| (op.node, RecognizedTurnCommitHost::new()))
        .collect()
}

pub(super) fn complete(
    operation: &LoweredHostCall,
    request: HostCallRequest,
    scheduler: &mut InstalledScheduler,
    commits: &mut Commits,
) -> Result<(), String> {
    if operation.node != request.node
        || operation.call != request.call
        || request.input.admitted_bytes != operation.binding.maximum_input_bytes
    {
        return Err("Body recognition adapter request differs from its planned operation".into());
    }
    let input = scheduler
        .host_value(request.input.value)
        .map_err(|error| format!("Body recognition adapter input: {error:?}"))?;
    let event;
    let result = match (
        operation.contract_id.as_str(),
        scheduler.drivers().get(usize::from(request.node.0)),
    ) {
        (SPEECH_RESULT_TO_EVENT_OPERATION, Some(InstalledBack::SpeechResultToEventStream(_))) => {
            event = conduit_tongues::recognition_result_to_terminal_event(input);
            event.as_deref().map(Some).map_err(|_| ())
        }
        (RECOGNIZED_TURN_COMMIT_OPERATION, Some(InstalledBack::RecognizedTurnCommit(_))) => {
            let (_, host) = commits
                .iter_mut()
                .find(|(node, _)| *node == request.node)
                .ok_or("Body recognition commit has no prepared storage")?;
            host.execute(input).map_err(|_| ())
        }
        _ => return Err("Body recognition adapter has no matching installed Back".into()),
    };
    let outcome = match result {
        Ok(bytes) => HostCallOutcome {
            disposition: HostCallDisposition::Completed,
            output: bytes
                .map(|bytes| {
                    let value = scheduler.store_host_value(bytes).map_err(|error| {
                        format!("store Body recognition adapter output: {error:?}")
                    })?;
                    BoundedValueRef::new(value, operation.binding.maximum_output_bytes).map_err(
                        |error| format!("bound Body recognition adapter output: {error:?}"),
                    )
                })
                .transpose()?,
            failure: None,
        },
        Err(()) => HostCallOutcome {
            disposition: HostCallDisposition::Failed,
            output: None,
            failure: Some(Failure {
                code: FailureCode::InvalidInput,
                detail: 0,
            }),
        },
    };
    scheduler
        .complete_host_call(request.node, request.request, outcome)
        .map_err(|error| format!("complete Body recognition adapter: {error:?}"))
}
