//! Resident execution of the same Tongues commit adapter used by fragments.
use super::*;
use crate::installed_std::generated_speech_commit_back::GeneratedSpeechCommitHost;
use conduit_kernel::NodeId;
use conduit_std_offers::{
    GENERATED_SPEECH_CLOSE_OPERATION, GENERATED_SPEECH_COMMIT_IMPLEMENTATION,
    GENERATED_SPEECH_DRAIN_OPERATION, GENERATED_SPEECH_PUSH_OPERATION,
};

pub(in crate::installed_std::body_kernel) type Commits = Vec<(NodeId, GeneratedSpeechCommitHost)>;

pub(in crate::installed_std::body_kernel) fn supports(operation: &LoweredHostCall) -> bool {
    matches!(
        operation.contract_id.as_str(),
        GENERATED_SPEECH_PUSH_OPERATION
            | GENERATED_SPEECH_DRAIN_OPERATION
            | GENERATED_SPEECH_CLOSE_OPERATION
    ) && operation.maximum_in_flight == 1
        && operation
            .target_kind
            .as_ref()
            .is_some_and(|kind| kind.as_str() == conduit_tongues::SPEAKABLE_TEXT_VALUE_KIND)
        && [
            conduit_tongues::MAXIMUM_PENDING_SPEECH_BYTES as u32,
            conduit_ai::MAXIMUM_GENERATED_REPLY_EVENT_BYTES as u32,
        ]
        .contains(&operation.binding.maximum_input_bytes)
        && operation.binding.maximum_output_bytes == conduit_tongues::SPEECH_COMMIT_QUEUE_BYTES
}

pub(in crate::installed_std::body_kernel) fn prepare<'a>(
    fragments: &[&PlanFragment],
    partitions: impl IntoIterator<Item = &'a KernelIdentityMap>,
) -> Result<Commits, String> {
    let mut commits = Vec::new();
    for (fragment, partition) in fragments.iter().zip(partitions) {
        for placement in &fragment.placements {
            if placement.implementation_id.as_str() != GENERATED_SPEECH_COMMIT_IMPLEMENTATION {
                continue;
            }
            let node = partition
                .node_for_placement(&placement.placement_id)
                .ok_or("generated speech placement has no lowered node")?;
            commits.push((
                node,
                GeneratedSpeechCommitHost::new(
                    placement.gear_id.as_str(),
                    placement.kind_id.as_str(),
                )?,
            ));
        }
    }
    Ok(commits)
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
        || !matches!(
            scheduler.drivers().get(usize::from(request.node.0)),
            Some(InstalledBack::GeneratedSpeechCommit(_))
        )
    {
        return Err("Body generated-speech request differs from its planned operation".into());
    }
    let input = scheduler
        .host_value(request.input.value)
        .map_err(|error| format!("read Body generated speech delta: {error:?}"))?;
    let (_, host) = commits
        .iter_mut()
        .find(|(node, _)| *node == request.node)
        .ok_or("Body generated-speech request has no planned host")?;
    let outcome = match host.execute(operation.contract_id.as_str(), input) {
        Ok(bytes) => HostCallOutcome {
            disposition: HostCallDisposition::Completed,
            output: bytes
                .map(|bytes| {
                    let value = scheduler
                        .store_host_value(bytes)
                        .map_err(|error| format!("store Body committed speech: {error:?}"))?;
                    BoundedValueRef::new(value, operation.binding.maximum_output_bytes)
                        .map_err(|error| format!("bound Body committed speech: {error:?}"))
                })
                .transpose()?,
            failure: None,
        },
        Err(_) => HostCallOutcome {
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
        .map_err(|error| format!("complete Body generated speech: {error:?}"))
}
