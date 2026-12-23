//! Prepared audio state and synchronous completion of bounded PCM calls.
use super::*;
use crate::installed_browser::{
    audio_filter, audio_gain::PreparedAudioGain, audio_tone::PreparedAudioTone,
};
use conduit_semantic_catalog::PreparedPcmLowPass;
#[derive(Default)]
pub(in crate::plot_runner::engine) struct Audio {
    tones: Option<PreparedAudioTone>,
    gains: Option<PreparedAudioGain>,
    filter: Option<Box<PreparedPcmLowPass>>,
}
impl Audio {
    pub(in crate::plot_runner::engine) fn prepare(placement: &PlannedGear) -> Result<Self, String> {
        Ok(Self {
            tones: PreparedAudioTone::for_placement(placement)?,
            gains: PreparedAudioGain::for_placement(placement)?,
            filter: audio_filter::for_placement(placement)?,
        })
    }
}
pub(super) fn complete(
    scheduler: &mut TourScheduler,
    operation: &HostCallRequirement,
    request: HostCallRequest,
) -> Result<bool, String> {
    if operation.contract_id.as_str() == audio_filter::FILTER_OPERATION {
        let filter = scheduler.audio[usize::from(request.node.0)]
            .filter
            .as_mut()
            .ok_or("missing prepared filter")?;
        let input = scheduler
            .kernel
            .host_value(request.input.value)
            .map_err(debug_error)?;
        let outcome = match filter.stage(input) {
            Ok(bytes) => HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output: Some(
                    BoundedValueRef::new(
                        scheduler
                            .kernel
                            .store_host_value(bytes)
                            .map_err(debug_error)?,
                        operation.maximum_output_bytes,
                    )
                    .map_err(debug_error)?,
                ),
                failure: None,
            },
            Err(reason) => HostCallOutcome {
                disposition: HostCallDisposition::Failed,
                output: None,
                failure: Some(filter_failure(reason)),
            },
        };
        // The unary Back retains this completion until the downstream Cord accepts it.
        scheduler
            .kernel
            .complete_host_call(request.node, request.request, outcome)
            .map_err(debug_error)?;
        if outcome.disposition == HostCallDisposition::Completed && !filter.commit() {
            return Err("missing staged filter history".into());
        }
        return Ok(true);
    }
    if operation.contract_id.as_str() == crate::installed_browser::audio_gain::UPDATE_OPERATION {
        let input = scheduler
            .kernel
            .host_value(request.input.value)
            .map_err(debug_error)?;
        let outcome = match scheduler.audio[usize::from(request.node.0)]
            .gains
            .as_mut()
            .ok_or("audio gain was not prepared before Play")?
            .update(input)
        {
            Ok(()) => HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output: None,
                failure: None,
            },
            Err(failure) => HostCallOutcome {
                disposition: HostCallDisposition::Failed,
                output: None,
                failure: Some(failure),
            },
        };
        scheduler
            .kernel
            .complete_host_call(request.node, request.request, outcome)
            .map_err(debug_error)?;
        return Ok(true);
    }
    if operation.contract_id.as_str() == crate::installed_browser::audio_gain::SCALE_OPERATION {
        let result = scheduler.audio[usize::from(request.node.0)]
            .gains
            .as_ref()
            .ok_or("audio gain was not prepared before Play")?
            .scale(
                scheduler
                    .kernel
                    .host_value(request.input.value)
                    .map_err(debug_error)?,
            );
        let outcome = match result {
            Ok((bytes, length)) => HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output: Some(
                    BoundedValueRef::new(
                        scheduler
                            .kernel
                            .store_host_value(&bytes[..length])
                            .map_err(debug_error)?,
                        operation.maximum_output_bytes,
                    )
                    .map_err(debug_error)?,
                ),
                failure: None,
            },
            Err(failure) => HostCallOutcome {
                disposition: HostCallDisposition::Failed,
                output: None,
                failure: Some(failure),
            },
        };
        scheduler
            .kernel
            .complete_host_call(request.node, request.request, outcome)
            .map_err(debug_error)?;
        return Ok(true);
    }
    if operation.contract_id.as_str() == crate::installed_browser::audio_tone::UPDATE_OPERATION {
        let input = scheduler
            .kernel
            .host_value(request.input.value)
            .map_err(debug_error)?;
        let outcome = match scheduler.audio[usize::from(request.node.0)]
            .tones
            .as_mut()
            .ok_or("continuous tone was not prepared before Play")?
            .update(input)
        {
            Ok(()) => HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output: None,
                failure: None,
            },
            Err(failure) => HostCallOutcome {
                disposition: HostCallDisposition::Failed,
                output: None,
                failure: Some(failure),
            },
        };
        scheduler
            .kernel
            .complete_host_call(request.node, request.request, outcome)
            .map_err(debug_error)?;
        return Ok(true);
    }
    if operation.contract_id.as_str() == crate::installed_browser::audio_tone::RENDER_OPERATION {
        let result = scheduler.audio[usize::from(request.node.0)]
            .tones
            .as_mut()
            .ok_or("continuous tone was not prepared before Play")?
            .render();
        let outcome = match result {
            Ok(bytes) => HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output: Some(
                    BoundedValueRef::new(
                        scheduler
                            .kernel
                            .store_host_value(&bytes)
                            .map_err(debug_error)?,
                        operation.maximum_output_bytes,
                    )
                    .map_err(debug_error)?,
                ),
                failure: None,
            },
            Err(failure) => HostCallOutcome {
                disposition: HostCallDisposition::Failed,
                output: None,
                failure: Some(failure),
            },
        };
        scheduler
            .kernel
            .complete_host_call(request.node, request.request, outcome)
            .map_err(debug_error)?;
        return Ok(true);
    }

    Ok(false)
}
fn filter_failure(reason: conduit_semantic_catalog::LowPassRefusal) -> conduit_kernel::Failure {
    use conduit_kernel::FailureCode;
    use conduit_semantic_catalog::LowPassRefusal::*;
    conduit_kernel::Failure {
        code: if matches!(reason, Cancelled) {
            FailureCode::Cancelled
        } else {
            FailureCode::InvalidInput
        },
        detail: match reason {
            InvalidProfile => 1,
            WrongInterval => 2,
            Pending => 3,
            Cancelled => 4,
            InvalidSample => 5,
            InvalidProgram => 6,
            Expression(_) => 7,
        },
    }
}
