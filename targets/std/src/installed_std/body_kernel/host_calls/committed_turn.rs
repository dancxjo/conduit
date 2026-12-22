//! Bounded projection of already committed user speech in a Body Play.
use super::*;

pub(in crate::installed_std::body_kernel) fn supports(operation: &LoweredHostCall) -> bool {
    operation.contract_id.as_str() == conduit_std_offers::COMMITTED_TURN_TO_TEXT_OPERATION
        && operation.maximum_in_flight == 1
        && operation
            .target_kind
            .as_ref()
            .is_some_and(|kind| kind.as_str() == conduit_tongues::COMMITTED_TURN_TO_TEXT_KIND)
        && operation.binding.maximum_input_bytes
            == conduit_tongues::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES as u32
        && operation.binding.maximum_output_bytes
            == conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES as u32
}

pub(super) fn complete(
    operation: &LoweredHostCall,
    request: HostCallRequest,
    scheduler: &mut InstalledScheduler,
) -> Result<(), String> {
    if operation.node != request.node
        || operation.call != request.call
        || request.input.admitted_bytes != operation.binding.maximum_input_bytes
        || !matches!(
            scheduler.drivers().get(usize::from(request.node.0)),
            Some(InstalledBack::RecognitionText(_))
        )
    {
        return Err("Body committed-turn request does not match the installed Back".into());
    }
    let mut output = [0; conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES];
    let input = scheduler
        .host_value(request.input.value)
        .map_err(|error| format!("Body committed-turn input: {error:?}"))?;
    let (disposition, output) =
        match conduit_tongues::project_committed_turn_into(input, &mut output) {
            Ok(size) => {
                let value = scheduler
                    .store_host_value(&output[..size])
                    .map_err(|error| format!("Body committed-turn output: {error:?}"))?;
                let bounded =
                    BoundedValueRef::new(value, operation.binding.maximum_output_bytes)
                        .map_err(|error| format!("Body committed-turn output bound: {error:?}"))?;
                (HostCallDisposition::Completed, Some(bounded))
            }
            Err(_) => (HostCallDisposition::Denied, None),
        };
    scheduler
        .complete_host_call(
            request.node,
            request.request,
            HostCallOutcome {
                disposition,
                output,
                failure: None,
            },
        )
        .map_err(|error| format!("Body committed-turn completion: {error:?}"))
}
