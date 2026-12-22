//! Shared dispatch for the bounded PCM converter.
use super::{InstalledBack, InstalledScheduler};
use crate::installed_std::pcm_profile_conversion_back::CONVERSION_OUTPUT_BYTES;
use conduit_kernel::{
    scheduler::HostCallRequest, BoundedValueRef, HostCallDisposition, HostCallOutcome,
};
use conduit_plan_lowering::lowering::LoweredHostCall;

pub(super) fn supports(operation: &LoweredHostCall) -> bool {
    operation.contract_id.as_str() == conduit_std_offers::AUDIO_CONVERT_PCM_OPERATION
        && operation
            .target_kind
            .as_ref()
            .is_some_and(|kind| kind.as_str() == conduit_audio::AUDIO_PCM_INFO_ID)
        && operation.maximum_in_flight == 1
        && operation.binding.maximum_input_bytes
            == conduit_std_offers::AUDIO_CONVERT_PCM_MAXIMUM_INPUT_BYTES
        && operation.binding.maximum_output_bytes
            == conduit_std_offers::AUDIO_CONVERT_PCM_MAXIMUM_OUTPUT_BYTES
}

pub(super) fn complete(
    operation: &LoweredHostCall,
    request: HostCallRequest,
    scheduler: &mut InstalledScheduler,
) -> Result<bool, String> {
    if !supports(operation) {
        return Ok(false);
    }
    if operation.node != request.node
        || operation.call != request.call
        || request.input.admitted_bytes != operation.binding.maximum_input_bytes
    {
        return Err("PCM conversion request differs from its planned operation".into());
    }
    let mut output = [0; CONVERSION_OUTPUT_BYTES];
    let converted = {
        let input = scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("PCM conversion input: {error:?}"))?;
        let Some(InstalledBack::PcmProfileConversion(back)) =
            scheduler.drivers().get(usize::from(request.node.0))
        else {
            return Err("PCM conversion request has no installed Back".into());
        };
        back.body_conversion
            .borrow_mut()
            .convert_into(input, &mut output)
    };
    let outcome = match converted {
        Ok(size) => {
            let value = scheduler
                .store_host_value(&output[..size])
                .map_err(|error| format!("PCM conversion output: {error:?}"))?;
            HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output: Some(
                    BoundedValueRef::new(value, operation.binding.maximum_output_bytes)
                        .map_err(|error| format!("PCM conversion output bound: {error:?}"))?,
                ),
                failure: None,
            }
        }
        Err(failure) => HostCallOutcome {
            disposition: HostCallDisposition::Failed,
            output: None,
            failure: Some(failure),
        },
    };
    scheduler
        .complete_host_call(request.node, request.request, outcome)
        .map_err(|error| format!("PCM conversion completion: {error:?}"))?;
    Ok(true)
}
