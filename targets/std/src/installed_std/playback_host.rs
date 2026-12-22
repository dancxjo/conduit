//! Shared exact selected playback dispatch for installed kernels.
use super::{audio_play_back, InstalledScheduler};
use crate::hosted_audio::{PlaybackLifecycle, PlaybackReport, PlaybackSession};
use conduit_kernel::{scheduler::HostCallRequest, NodeId};
use conduit_plan_lowering::lowering::LoweredHostCall;

pub(super) type Sessions = Vec<(NodeId, PlaybackSession)>;

pub(super) fn supports(operation: &LoweredHostCall) -> bool {
    operation.contract_id.as_str() == audio_play_back::HOST_CALL
        && operation.maximum_in_flight == 1
        && operation
            .target_kind
            .as_ref()
            .is_some_and(|kind| kind.as_str() == conduit_audio::AUDIO_PCM_INFO_ID)
        && operation.binding.maximum_input_bytes
            == conduit_semantic_catalog::AUDIO_PLAY_ALSA_PCM_BLOCK_BYTES
        && operation.binding.maximum_output_bytes == 0
}

pub(super) fn complete(
    operation: &LoweredHostCall,
    request: HostCallRequest,
    scheduler: &mut InstalledScheduler,
    sessions: &mut [(NodeId, PlaybackSession)],
) -> Result<(), String> {
    if operation.node != request.node
        || operation.call != request.call
        || request.input.admitted_bytes != operation.binding.maximum_input_bytes
    {
        return Err("Body playback request differs from its planned operation".into());
    }
    let session = sessions
        .iter_mut()
        .find(|(node, _)| *node == request.node)
        .map(|(_, session)| session)
        .ok_or("Body playback request has no selected session")?;
    let input = scheduler
        .host_value(request.input.value)
        .map_err(|error| format!("Body playback input: {error:?}"))?;
    let outcome = audio_play_back::execute(session, input);
    scheduler
        .complete_host_call(request.node, request.request, outcome)
        .map_err(|error| format!("Body playback completion: {error:?}"))?;
    Ok(())
}

pub(super) fn retire(mut sessions: Sessions) -> (Vec<PlaybackReport>, Option<String>) {
    let mut failure = None;
    let reports = sessions
        .iter_mut()
        .map(|(_, session)| {
            if session.lifecycle() != PlaybackLifecycle::StoppedClosed {
                if let Err(error) = session.stop() {
                    failure.get_or_insert_with(|| format!("close Body playback: {error:?}"));
                }
            }
            session.report()
        })
        .collect();
    (reports, failure)
}
