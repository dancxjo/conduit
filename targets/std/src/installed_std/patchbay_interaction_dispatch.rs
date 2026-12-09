//! Dispatch an exact Patchbay Host Call to its admitted owner receiver.
use super::InstalledScheduler;
use conduit_kernel::scheduler::HostCallRequest;

pub(super) fn perform(
    scheduler: &mut InstalledScheduler,
    request: HostCallRequest,
    fore_output: &mut Option<&mut dyn crate::body_execution::BodyForeOutputAdapter>,
) -> Result<(), String> {
    let host = fore_output
        .as_mut()
        .and_then(|adapter| adapter.patchbay_interaction_host())
        .ok_or("Patchbay Host Call lost its admitted owner receiver")?;
    let input = scheduler
        .host_value(request.input.value)
        .map_err(|error| format!("Patchbay Host Call value: {error:?}"))?;
    let outcome = host.apply_interaction(input);
    scheduler
        .complete_host_call(request.node, request.request, outcome)
        .map_err(|error| format!("Patchbay Host Call completion: {error:?}"))?;
    Ok(())
}
