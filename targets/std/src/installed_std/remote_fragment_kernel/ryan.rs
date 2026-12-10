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

pub(super) type Sessions = Vec<(NodeId, PreparedRyanStream, Option<HostCallRequest>)>;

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
    let (_, session, _) = sessions
        .iter_mut()
        .find(|(node, _, _)| *node == request.node)
        .ok_or("Body Ryan request has no selected session")?;
    let mut encoded = [0; conduit_std_offers::RYAN_REPLY_PCM_BLOCK_BYTES as usize
        + conduit_audio::PCM_REPLY_EVENT_PREFIX_BYTES];
    let result = match operation.contract_id.as_str() {
        conduit_std_offers::RYAN_STREAM_OPERATION => session.next(input, cancelled),
        conduit_std_offers::RYAN_REPLY_STREAM_OPERATION => {
            match session.next_pcm_reply_event(input, cancelled) {
                Ok(Some(event)) => event
                    .encode_into(&mut encoded)
                    .map(|length| Some(&encoded[..length]))
                    .map_err(|_| RyanStreamFailure::InvalidLimits),
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            }
        }
        _ => return Err("Body Ryan request selected an unknown Host Call".into()),
    };
    complete_result(
        request,
        operation.binding.maximum_output_bytes,
        scheduler,
        result,
    )
}

fn complete_result(
    request: HostCallRequest,
    maximum_output_bytes: u32,
    scheduler: &mut InstalledScheduler,
    result: Result<Option<&[u8]>, RyanStreamFailure>,
) -> Result<(), String> {
    let outcome = match result {
        Ok(block) => HostCallOutcome {
            disposition: HostCallDisposition::Completed,
            output: block
                .map(|bytes| {
                    let value = scheduler
                        .store_host_value(bytes)
                        .map_err(|error| format!("store Body Ryan PCM: {error:?}"))?;
                    BoundedValueRef::new(value, maximum_output_bytes)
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
                RyanStreamFailure::ReplyLimit => (
                    HostCallDisposition::Failed,
                    FailureCode::WorkBudgetExhausted,
                    4,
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
    pub(super) fn dispatch_ryan_reply_segment(
        &mut self,
        request: HostCallRequest,
        cancelled: impl Fn() -> bool,
    ) -> Result<bool, String> {
        let operation = self
            .lowered
            .host_calls
            .iter()
            .find(|op| op.node == request.node && op.call == request.call)
            .ok_or("Ryan dispatch has no exact lowered operation")?;
        if operation.contract_id.as_str() != conduit_std_offers::RYAN_REPLY_STREAM_OPERATION {
            return Ok(false);
        }
        let input = self
            .scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("read Body Ryan input: {error:?}"))?;
        if input == [0] {
            return Ok(false);
        }
        if request.input.admitted_bytes != operation.binding.maximum_input_bytes
            || !self.scheduler.host_call_is_pending(request)
            || !matches!(
                self.scheduler.drivers().get(usize::from(request.node.0)),
                Some(InstalledBack::SpeechSynthesis(_))
            )
        {
            return Err("Ryan segment differs from its admitted host call".into());
        }
        let (_, session, pending) = self
            .ryan
            .iter_mut()
            .find(|(node, _, _)| *node == request.node)
            .ok_or("Ryan segment has no exact prepared session")?;
        if pending.is_some() {
            return Err("Ryan session already has pending synthesis".into());
        }
        match session.dispatch_reply_segment(input, cancelled) {
            Ok(false) => Ok(false),
            Ok(true) => {
                *pending = Some(request);
                Ok(true)
            }
            Err(error) => {
                let _ = session.retire();
                complete_result(
                    request,
                    operation.binding.maximum_output_bytes,
                    &mut self.scheduler,
                    Err(error),
                )?;
                Ok(true)
            }
        }
    }

    pub(super) fn progress_ryan_reply_segment(
        &mut self,
        cancelled: impl Fn() -> bool,
    ) -> Result<bool, String> {
        for (_, session, pending) in &mut self.ryan {
            let Some(request) = *pending else {
                continue;
            };
            let Some(result) = session.poll_reply_segment(&cancelled) else {
                continue;
            };
            let output_limit = self
                .lowered
                .host_calls
                .iter()
                .find(|op| op.node == request.node && op.call == request.call)
                .ok_or("Ryan completion lost its exact lowered operation")?
                .binding
                .maximum_output_bytes;
            let mut encoded = [0; conduit_std_offers::RYAN_REPLY_PCM_BLOCK_BYTES as usize
                + conduit_audio::PCM_REPLY_EVENT_PREFIX_BYTES];
            let result = result.and_then(|event| {
                event
                    .encode_into(&mut encoded)
                    .map(|length| Some(&encoded[..length]))
                    .map_err(|_| RyanStreamFailure::InvalidLimits)
            });
            if result.is_err() {
                let _ = session.retire();
            }
            *pending = None;
            complete_result(request, output_limit, &mut self.scheduler, result)?;
            return Ok(true);
        }
        Ok(false)
    }

    pub(super) fn cancel_ryan_reply_segment(
        &mut self,
        cancellation: conduit_kernel::scheduler::HostCallCancellation,
    ) -> Result<bool, String> {
        let Some((_, session, pending)) = self.ryan.iter_mut().find(|(_, _, pending)| {
            pending.is_some_and(|request| {
                request.node == cancellation.node
                    && request.call == cancellation.call
                    && request.request == cancellation.request
            })
        }) else {
            return Ok(false);
        };
        let request = pending.take().expect("matched pending Ryan request");
        session.retire()?;
        complete_result(
            request,
            0,
            &mut self.scheduler,
            Err(RyanStreamFailure::Cancelled),
        )?;
        Ok(true)
    }

    #[cfg(test)]
    pub(crate) fn has_pending_ryan_pcm(&self) -> bool {
        self.ryan
            .iter()
            .any(|(_, session, _)| session.has_pending_pcm())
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
            sessions.push((node, session, None));
        }
        self.ryan = sessions;
        Ok(())
    }

    pub(crate) fn retire_ryan_sessions(&mut self) -> Result<(), String> {
        for (_, session, _) in &mut self.ryan {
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
