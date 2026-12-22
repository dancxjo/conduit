//! Exact Body Host Calls for one finite PCM recognition window.
use super::*;
use crate::installed_std::speech_recognition_adapter_back::SpeechWindowToClipHost;
use conduit_kernel::{CordEndpoint, NodeId, PortId};
use conduit_plan_lowering::lowering::LoweredPlanFragment;
use conduit_std_offers::{SPEECH_WINDOW_CLOSE_OPERATION, SPEECH_WINDOW_PUSH_OPERATION};

pub(in crate::installed_std::body_kernel) type Windows = Vec<Window>;

pub(in crate::installed_std::body_kernel) struct Window {
    node: NodeId,
    clip_limit: u32,
    host: SpeechWindowToClipHost,
}

const CLIP_EXCEEDS_SELECTED_CORD: u16 = 1;

pub(in crate::installed_std::body_kernel) fn supports(operation: &LoweredHostCall) -> bool {
    let (target, input, output) = match operation.contract_id.as_str() {
        SPEECH_WINDOW_PUSH_OPERATION => (
            conduit_audio::AUDIO_PCM_INFO_ID,
            conduit_audio::MAXIMUM_PCM_FRAME_BYTES
                + conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN as u32,
            0,
        ),
        SPEECH_WINDOW_CLOSE_OPERATION => (
            conduit_tongues::SPEECH_WINDOW_TO_CLIP_KIND,
            1,
            conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32,
        ),
        _ => return false,
    };
    operation.maximum_in_flight == 1
        && operation
            .target_kind
            .as_ref()
            .is_some_and(|kind| kind.as_str() == target)
        && operation.binding.maximum_input_bytes == input
        && operation.binding.maximum_output_bytes == output
}

pub(in crate::installed_std::body_kernel) fn prepare(
    partitions: &[LoweredPlanFragment],
) -> Windows {
    partitions
        .iter()
        .flat_map(|partition| {
            partition
                .host_calls
                .iter()
                .filter(|operation| {
                    operation.contract_id.as_str() == SPEECH_WINDOW_CLOSE_OPERATION
                        && supports(operation)
                })
                .map(|operation| {
                    let source = CordEndpoint::local(operation.node, PortId(0));
                    let clip_limit = partition
                        .cords
                        .iter()
                        .filter(|cord| {
                            cord.spec.source == source
                                && cord.spec.track == conduit_core::AssignedConnectionTrack::Payload
                        })
                        .fold(operation.binding.maximum_output_bytes, |limit, cord| {
                            limit
                                .min(cord.spec.byte_capacity)
                                .min(cord.spec.maximum_value_bytes)
                        });
                    Window {
                        node: operation.node,
                        clip_limit,
                        host: SpeechWindowToClipHost::new(),
                    }
                })
        })
        .collect()
}

pub(super) fn complete(
    operation: &LoweredHostCall,
    request: HostCallRequest,
    scheduler: &mut InstalledScheduler,
    windows: &mut Windows,
) -> Result<(), String> {
    if operation.node != request.node
        || operation.call != request.call
        || request.input.admitted_bytes != operation.binding.maximum_input_bytes
        || !matches!(
            scheduler.drivers().get(usize::from(request.node.0)),
            Some(InstalledBack::SpeechWindowToClip(_))
        )
    {
        return Err("speech window request differs from its planned operation".into());
    }
    let window = windows
        .iter_mut()
        .find(|window| window.node == request.node)
        .ok_or("speech window has no prepared storage")?;
    let input = scheduler
        .host_value(request.input.value)
        .map_err(|error| format!("Body speech window input: {error:?}"))?;
    let result = if operation.contract_id.as_str() == SPEECH_WINDOW_PUSH_OPERATION {
        window.host.push(input).map(|()| None)
    } else {
        window.host.finish_window().map(Some)
    };
    let outcome = match result {
        Ok(Some(bytes)) if bytes.len() > window.clip_limit as usize => HostCallOutcome {
            disposition: HostCallDisposition::Failed,
            output: None,
            failure: Some(Failure {
                code: FailureCode::StorageExhausted,
                detail: CLIP_EXCEEDS_SELECTED_CORD,
            }),
        },
        Ok(bytes) => {
            let output = bytes
                .map(|bytes| {
                    let value = scheduler
                        .store_host_value(bytes)
                        .map_err(|error| format!("store Body speech clip: {error:?}"))?;
                    BoundedValueRef::new(value, operation.binding.maximum_output_bytes)
                        .map_err(|error| format!("bound Body speech clip: {error:?}"))
                })
                .transpose()?;
            HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output,
                failure: None,
            }
        }
        Err(_) => {
            window.host.cancel();
            HostCallOutcome {
                disposition: HostCallDisposition::Failed,
                output: None,
                failure: Some(Failure {
                    code: FailureCode::InvalidInput,
                    detail: 0,
                }),
            }
        }
    };
    scheduler
        .complete_host_call(request.node, request.request, outcome)
        .map_err(|error| format!("complete Body speech window operation: {error:?}"))
}
