//! Shared installed completion for a selected Ryan speech session.
use super::super::{InstalledBack, InstalledScheduler};
use super::InstalledRemoteFragment;
use crate::native_model_backing::ryan_provider::RyanBodyProvider;
use crate::native_model_backing::speech_stream::{PreparedRyanStream, RyanStreamFailure};
use conduit_core::PlanFragment;
use conduit_kernel::{
    scheduler::HostCallRequest, BoundedValueRef, Failure, FailureCode, HostCallDisposition,
    HostCallOutcome, NodeId,
};
use conduit_plan_lowering::lowering::LoweredHostCall;

pub(super) type Sessions = Vec<(NodeId, PreparedRyanStream)>;

pub(super) fn complete(
    operation: &LoweredHostCall,
    request: HostCallRequest,
    scheduler: &mut InstalledScheduler,
    sessions: &mut Sessions,
    cancelled: impl Fn() -> bool,
) -> Result<(), String> {
    if operation.node != request.node
        || operation.call != request.call
        || !matches!(
            scheduler.drivers().get(usize::from(request.node.0)),
            Some(InstalledBack::SpeechSynthesis(_))
        )
    {
        return Err("Body Ryan request differs from its planned speech Back".into());
    }
    let input = scheduler
        .host_value(request.input.value)
        .map_err(|error| format!("read Body Ryan input: {error:?}"))?;
    if request.input.admitted_bytes != operation.binding.maximum_input_bytes
        && !(request.input.admitted_bytes == 1 && input == [0])
    {
        return Err("Body Ryan request differs from its planned input extent".into());
    }
    let (_, session) = sessions
        .iter_mut()
        .find(|(node, _)| *node == request.node)
        .ok_or("Body Ryan request has no selected session")?;
    let mut encoded = [0; conduit_std_offers::RYAN_PCM_BLOCK_BYTES as usize
        + conduit_audio::PCM_REPLY_EVENT_PREFIX_BYTES];
    let result = match operation.contract_id.as_str() {
        conduit_std_offers::RYAN_STREAM_OPERATION => session.next(input, cancelled),
        conduit_std_offers::RYAN_REPLY_STREAM_OPERATION => session
            .next_pcm_reply_event(input, cancelled)
            .and_then(|event| {
                event
                    .map(|event| {
                        let length = event
                            .encode_into(&mut encoded)
                            .map_err(|_| RyanStreamFailure::InvalidLimits)?;
                        Ok(&encoded[..length])
                    })
                    .transpose()
            }),
        _ => return Err("Body Ryan request selected an unknown Host Call".into()),
    };
    let outcome = match result {
        Ok(block) => HostCallOutcome {
            disposition: HostCallDisposition::Completed,
            output: block
                .map(|bytes| {
                    let value = scheduler
                        .store_host_value(bytes)
                        .map_err(|error| format!("store Body Ryan PCM: {error:?}"))?;
                    BoundedValueRef::new(value, operation.binding.maximum_output_bytes)
                        .map_err(|error| format!("bound Body Ryan PCM: {error:?}"))
                })
                .transpose()?,
            failure: None,
        },
        Err(error) => {
            use crate::native_model_backing::NativeBackingRefusal as Refusal;
            let (disposition, code, detail) = match error {
                RyanStreamFailure::Cancelled => {
                    (HostCallDisposition::Cancelled, FailureCode::Cancelled, 0)
                }
                RyanStreamFailure::InvalidInput
                | RyanStreamFailure::Provider(Refusal::InvalidInput) => {
                    (HostCallDisposition::Failed, FailureCode::InvalidInput, 0)
                }
                RyanStreamFailure::SegmentLimit => (
                    HostCallDisposition::Failed,
                    FailureCode::WorkBudgetExhausted,
                    1,
                ),
                RyanStreamFailure::FrameLimit => (
                    HostCallDisposition::Failed,
                    FailureCode::WorkBudgetExhausted,
                    2,
                ),
                RyanStreamFailure::Provider(Refusal::Capacity) => (
                    HostCallDisposition::Failed,
                    FailureCode::WorkBudgetExhausted,
                    3,
                ),
                RyanStreamFailure::TimedOut => {
                    (HostCallDisposition::Failed, FailureCode::HostCallFailed, 1)
                }
                RyanStreamFailure::Provider(Refusal::ExecutionBoundary) => {
                    (HostCallDisposition::Failed, FailureCode::HostCallFailed, 2)
                }
                RyanStreamFailure::Provider(Refusal::ProviderLost) => {
                    (HostCallDisposition::Failed, FailureCode::HostCallFailed, 3)
                }
                _ => (HostCallDisposition::Failed, FailureCode::HostCallFailed, 0),
            };
            HostCallOutcome {
                disposition,
                output: None,
                failure: Some(Failure { code, detail }),
            }
        }
    };
    scheduler
        .complete_host_call(request.node, request.request, outcome)
        .map_err(|error| format!("complete Body Ryan speech: {error:?}"))
}

impl InstalledRemoteFragment {
    #[cfg(test)]
    pub(crate) fn has_pending_ryan_pcm(&self) -> bool {
        self.ryan
            .iter()
            .any(|(_, session)| session.has_pending_pcm())
    }

    pub(crate) fn prepare_ryan_sessions(
        &mut self,
        fragment: &PlanFragment,
        provider: Option<&RyanBodyProvider>,
    ) -> Result<(), String> {
        self.prepare_ryan_sessions_with(fragment, provider, None)
    }

    pub(crate) fn prepare_ryan_sessions_with(
        &mut self,
        fragment: &PlanFragment,
        provider: Option<&RyanBodyProvider>,
        ledger: Option<&crate::kernel_preparation::KernelResourceLedger>,
    ) -> Result<(), String> {
        use sha2::{Digest, Sha256};
        let placements = fragment
            .placements
            .iter()
            .filter(|placement| is_ryan(placement));
        let mut sessions = Vec::with_capacity(placements.clone().count());
        for placement in placements {
            let provider =
                provider.ok_or("selected remote Ryan Back has no initialized provider")?;
            let node = self
                .lowered
                .identity
                .node_for_placement(&placement.placement_id)
                .ok_or("selected remote Ryan Back has no exact lowered node")?;
            let digest = Sha256::digest(placement.placement_id.as_str().as_bytes());
            let seed = u64::from_le_bytes(digest[..8].try_into().expect("fixed placement digest"));
            let session = match ledger {
                Some(ledger) => provider.start_funded(placement, seed, ledger)?,
                None => provider.start(placement, seed)?,
            };
            sessions.push((node, session));
        }
        self.ryan = sessions;
        Ok(())
    }

    pub(crate) fn retire_ryan_sessions(&mut self) -> Result<(), String> {
        for (_, session) in &mut self.ryan {
            session.retire()?;
        }
        self.ryan.clear();
        Ok(())
    }
}

fn is_ryan(placement: &conduit_core::PlannedGear) -> bool {
    matches!(
        placement.implementation_id.as_str(),
        conduit_std_offers::RYAN_STREAM_IMPLEMENTATION
            | conduit_std_offers::RYAN_REPLY_STREAM_IMPLEMENTATION
    )
}

pub(super) fn session_table_backing_bytes(fragment: &PlanFragment) -> Option<usize> {
    fragment
        .placements
        .iter()
        .filter(|placement| is_ryan(placement))
        .count()
        .checked_mul(core::mem::size_of::<(NodeId, PreparedRyanStream)>())
}
