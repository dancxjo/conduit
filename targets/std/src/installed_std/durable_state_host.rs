//! Shared exact State recovery/commit completion for fragment and Body kernels.
use super::*;
use conduit_kernel::scheduler::HostCallRequest;
pub(super) fn outcome(
    scheduler: &mut InstalledScheduler,
    operation: &conduit_plan_lowering::lowering::LoweredHostCall,
    request: HostCallRequest,
    host: &mut crate::state_value::InstalledDurableStateHost,
) -> Result<HostCallOutcome, String> {
    let input = scheduler
        .host_value(request.input.value)
        .map_err(|error| format!("read durable State request: {error:?}"))?;
    let result = if operation.contract_id.as_str()
        == conduit_std_offers::STATE_VALUE_DURABLE_RECOVER_HOST_CALL
    {
        match input {
            [1] => host.recover_metadata(),
            metadata => host.recover_exact(metadata),
        }
    } else {
        host.commit(input)
    };
    let outcome = match result {
        Ok(encoded) => {
            let value = scheduler
                .store_host_value(encoded)
                .map_err(|error| format!("store durable State receipt: {error:?}"))?;
            HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output: Some(
                    BoundedValueRef::new(value, operation.binding.maximum_output_bytes)
                        .map_err(|error| format!("bound durable State receipt: {error:?}"))?,
                ),
                failure: None,
            }
        }
        Err(refusal) => HostCallOutcome {
            disposition: HostCallDisposition::Failed,
            output: None,
            failure: Some(conduit_kernel::Failure {
                code: conduit_kernel::FailureCode::HostCallFailed,
                detail: match refusal {
                    crate::state_value::DurableStateRefusal::InvalidBinding => 1,
                    crate::state_value::DurableStateRefusal::ValueTooLarge => 2,
                    crate::state_value::DurableStateRefusal::GenerationGap => 3,
                    crate::state_value::DurableStateRefusal::ConflictingDigest => 4,
                    crate::state_value::DurableStateRefusal::Corrupt => 5,
                    crate::state_value::DurableStateRefusal::Incompatible => 6,
                    crate::state_value::DurableStateRefusal::Lost => 7,
                    crate::state_value::DurableStateRefusal::StaleRecovery => 8,
                    crate::state_value::DurableStateRefusal::InvalidReceipt => 9,
                    crate::state_value::DurableStateRefusal::PublicationBusy => 10,
                },
            }),
        },
    };
    Ok(outcome)
}
