//! One selected JSON operation; exact lowered node precedes shared call IDs.
use crate::json_snapshot_file::{
    JsonSnapshotFileRefusal, PreparedJsonSnapshot, SelectedJsonSnapshotResidence,
};
use conduit_core::{AuthorityBinding, PlanFragment};
use conduit_kernel::{
    scheduler::HostCallRequest, BoundedValueRef, Failure, FailureCode, HostCallDisposition,
    HostCallId, HostCallOutcome, NodeId,
};
use conduit_plan_lowering::lowering::{KernelIdentityMap, LoweredHostCall};

pub(crate) struct JsonSnapshotHost<'a> {
    node: NodeId,
    write: bool,
    authority: AuthorityBinding,
    provider: PreparedJsonSnapshot<'a>,
    recovery_digest: Option<[u8; 32]>,
    request: RequestState,
}
impl<'a> JsonSnapshotHost<'a> {
    pub(super) fn prepare(
        fragment: &PlanFragment,
        identity: &KernelIdentityMap,
        selected: Option<&'a SelectedJsonSnapshotResidence>,
    ) -> Result<Option<Self>, String> {
        Self::prepare_for_base(
            fragment,
            identity,
            selected,
            conduit_std_offers::JSON_SNAPSHOT_BASE,
        )
    }
    pub(super) fn prepare_for_base(
        fragment: &PlanFragment,
        identity: &KernelIdentityMap,
        selected: Option<&'a SelectedJsonSnapshotResidence>,
        expected_base: &str,
    ) -> Result<Option<Self>, String> {
        let mut result = None;
        for placement in &fragment.placements {
            let write = match placement.implementation_id.as_str() {
                conduit_std_offers::JSON_SNAPSHOT_PUBLISH_IMPLEMENTATION => true,
                conduit_std_offers::JSON_SNAPSHOT_READ_IMPLEMENTATION => false,
                _ => continue,
            };
            if result.is_some() {
                return Err("selected JSON snapshot admits one operation per Play".into());
            }
            let selected =
                selected.ok_or("JSON snapshot has no independently selected residence")?;
            let provider =
                PreparedJsonSnapshot::prepare_for_base(selected, placement, expected_base)
                    .map_err(|error| format!("prepare selected JSON snapshot: {error:?}"))?;
            let node = identity
                .node_for_placement(&placement.placement_id)
                .ok_or("JSON snapshot placement was not lowered")?;
            result = Some(Self {
                node,
                write,
                authority: placement.authority[0].clone(),
                provider,
                recovery_digest: None,
                request: RequestState::Ready,
            });
        }
        if selected.is_some() && result.is_none() {
            return Err("selected JSON residence has no exact operation in this fragment".into());
        }
        Ok(result)
    }
    /// Prepare one recording Back and its selected file effect together at the
    /// lowered node, with the same independently retained producer context and
    /// reference. The returned observer is evidence only after kernel commit.
    pub(super) fn prepare_recording(
        identity: &KernelIdentityMap,
        placement: &conduit_core::PlannedGear,
        selected: &'a SelectedJsonSnapshotResidence,
        expected_base: &str,
        producer: &crate::json_snapshot_selection::recording::RecordingSelection,
        recovery_digest: Option<[u8; 32]>,
    ) -> Result<
        (
            Self,
            super::back::InstalledBack,
            conduit_dht11_observation::recording_publication::RecordingCommitObserver,
        ),
        String,
    > {
        let node = identity
            .node_for_placement(&placement.placement_id)
            .ok_or("recording snapshot placement was not lowered")?;
        let provider = PreparedJsonSnapshot::prepare_recording(
            selected,
            placement,
            expected_base,
            producer.context(),
            producer.contract(),
            producer.samples(),
        )
        .map_err(|error| format!("prepare selected recording snapshot: {error:?}"))?;
        let (back, observer) =
            conduit_dht11_observation::recording_publication::RecordingSnapshotBack::prepare(
                producer.context(),
                producer.contract(),
                producer.samples(),
                selected.reference(),
            )
            .map_err(|error| format!("prepare selected recording Back: {error:?}"))?;
        let [authority] = placement.authority.as_slice() else {
            return Err("recording snapshot requires one exact authority".into());
        };
        Ok((
            Self {
                node,
                write: true,
                authority: authority.clone(),
                provider,
                recovery_digest,
                request: RequestState::Ready,
            },
            super::back::InstalledBack::RecordingSnapshot(Box::new(back)),
            observer,
        ))
    }
    pub(super) fn contains_node(&self, node: NodeId) -> bool {
        self.node == node
    }
    pub(crate) fn execute(
        &mut self,
        request: HostCallRequest,
        input: &[u8],
    ) -> Result<PendingJsonSnapshot<'_>, JsonSnapshotFileRefusal> {
        if request.node != self.node
            || request.call != HostCallId(0)
            || request.input.value.byte_len as usize != input.len()
        {
            return Err(JsonSnapshotFileRefusal::InvalidBinding);
        }
        if self.request != RequestState::Ready {
            return Err(JsonSnapshotFileRefusal::Unavailable);
        }
        self.request = RequestState::Pending(request);
        let result = match (self.write, self.recovery_digest) {
            (true, Some(expected)) => {
                use sha2::{Digest, Sha256};
                if <[u8; 32]>::from(Sha256::digest(input)) == expected {
                    self.provider.reconcile_recording(&self.authority, input)
                } else {
                    Err(JsonSnapshotFileRefusal::WrongReference)
                }
            }
            (true, None) => self.provider.publish(&self.authority, input),
            (false, _) => self.provider.read(&self.authority, input),
        };
        Ok(PendingJsonSnapshot {
            original: request,
            state: &mut self.request,
            result,
        })
    }
}

#[derive(PartialEq, Eq)]
enum RequestState {
    Ready,
    Pending(HostCallRequest),
    Retired,
}

/// The caller owns this receipt until the kernel settles the exact request.
/// Its bytes borrow the prepared file/reference backing through delivery.
pub(crate) struct PendingJsonSnapshot<'a> {
    original: HostCallRequest,
    state: &'a mut RequestState,
    result: Result<&'a [u8], JsonSnapshotFileRefusal>,
}

impl PendingJsonSnapshot<'_> {
    fn deliver(
        &mut self,
        request: HostCallRequest,
        accept: impl FnOnce(Result<&[u8], &JsonSnapshotFileRefusal>) -> Result<(), String>,
    ) -> Result<(), String> {
        if request != self.original || *self.state != RequestState::Pending(request) {
            return Err("JSON snapshot completion differs from its pending request".into());
        }
        accept(self.result.as_deref())?;
        *self.state = RequestState::Retired;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn into_fixture_result(self) -> Result<Vec<u8>, JsonSnapshotFileRefusal> {
        self.result.map(<[u8]>::to_vec)
    }
}

pub(super) fn complete(
    scheduler: &mut super::InstalledScheduler,
    operation: &LoweredHostCall,
    request: HostCallRequest,
    result: Result<PendingJsonSnapshot<'_>, JsonSnapshotFileRefusal>,
) -> Result<(), String> {
    let mut completion = result.map_err(|error| format!("dispatch JSON snapshot: {error:?}"))?;
    completion.deliver(request, |result| {
        complete_result(scheduler, operation, request, result)
    })
}

fn complete_result(
    scheduler: &mut super::InstalledScheduler,
    operation: &LoweredHostCall,
    request: HostCallRequest,
    result: Result<&[u8], &JsonSnapshotFileRefusal>,
) -> Result<(), String> {
    if operation.node != request.node
        || operation.call != request.call
        || !scheduler.host_call_is_pending(request)
    {
        return Err("JSON snapshot completion has no current lowered request".into());
    }
    let outcome = match result {
        Ok(bytes) => {
            if bytes.len() > operation.binding.maximum_output_bytes as usize {
                return Err("JSON snapshot output exceeds its prepared bound".into());
            }
            let value = scheduler
                .store_host_value(bytes)
                .map_err(|error| format!("store JSON snapshot output: {error:?}"))?;
            HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output: Some(
                    BoundedValueRef::new(value, operation.binding.maximum_output_bytes)
                        .map_err(|error| format!("bound JSON snapshot output: {error:?}"))?,
                ),
                failure: None,
            }
        }
        Err(error) => {
            let code = match error {
                JsonSnapshotFileRefusal::WrongReference
                | JsonSnapshotFileRefusal::InvalidJson(_) => FailureCode::InvalidInput,
                JsonSnapshotFileRefusal::InvalidBinding
                | JsonSnapshotFileRefusal::File(
                    conduit_linux_snapshot_store::FileSnapshotRefusal::Binding(_),
                ) => FailureCode::HostCallDenied,
                _ => FailureCode::HostCallFailed,
            };
            HostCallOutcome {
                disposition: if code == FailureCode::HostCallDenied {
                    HostCallDisposition::Denied
                } else {
                    HostCallDisposition::Failed
                },
                output: None,
                failure: Some(Failure {
                    code,
                    detail: error.detail(),
                }),
            }
        }
    };
    let completed = scheduler.complete_host_call(request.node, request.request, outcome);
    if completed.is_err() {
        if let Some(value) = outcome.output {
            scheduler
                .discard_host_value(value.value)
                .map_err(|error| format!("discard rejected JSON snapshot output: {error:?}"))?;
        }
    }
    completed.map_err(|error| format!("complete JSON snapshot operation: {error:?}"))
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare_recording_test<'a>(
    identity: &KernelIdentityMap,
    placement: &conduit_core::PlannedGear,
    selected: &'a SelectedJsonSnapshotResidence,
    expected_base: &str,
    producer: &crate::json_snapshot_selection::recording::RecordingSelection,
) -> Result<
    (
        JsonSnapshotHost<'a>,
        impl conduit_kernel::scheduler::StepBack<1>,
        conduit_dht11_observation::recording_publication::RecordingCommitObserver,
        usize,
    ),
    String,
> {
    let (host, back, observer) = JsonSnapshotHost::prepare_recording(
        identity,
        placement,
        selected,
        expected_base,
        producer,
        None,
    )?;
    let retained = back.allocation_capacity();
    Ok((host, back, observer, retained))
}
