//! Route the ordinary speech commitment Host Calls in a funded Body kernel.
use super::*;
use conduit_core::PlannedGear;
use conduit_kernel::NodeId;

pub(super) struct SpeechCommit {
    pub(super) reserved_bytes: usize,
    node: NodeId,
    host: super::super::generated_speech_commit_back::GeneratedSpeechCommitHost,
}

pub(super) fn supports(gear: &PlannedGear) -> bool {
    gear.implementation_id.as_str()
        == conduit_std_offers::GENERATED_SPEECH_COMMIT_TURNS_IMPLEMENTATION
}

pub(super) fn handles(operation: &LoweredHostCall) -> bool {
    matches!(
        operation.contract_id.as_str(),
        conduit_std_offers::GENERATED_SPEECH_PUSH_OPERATION
            | conduit_std_offers::GENERATED_SPEECH_DRAIN_OPERATION
            | conduit_std_offers::GENERATED_SPEECH_CLOSE_OPERATION
    )
}

pub(super) fn backing_bytes(gear: &PlannedGear) -> Result<usize, String> {
    use conduit_tongues::{
        MAXIMUM_COMMITTED_SEGMENTS, MAXIMUM_PENDING_SPEECH_BYTES, SPEECH_COMMIT_QUEUE_BYTES,
    };
    // Reserve the complete batch and the temporary Tongues segmentation extent.
    // The UTF-8 input bounds the number of character offsets independently of script.
    let text = MAXIMUM_PENDING_SPEECH_BYTES + conduit_ai::MAXIMUM_GENERATED_TEXT_CHUNK_BYTES;
    let identity = gear
        .gear_id
        .as_str()
        .len()
        .checked_add(32)
        .ok_or("speech commitment identity extent overflow")?;
    let slot = std::mem::size_of::<conduit_tongues::SpeakableSegment>();
    [
        std::mem::size_of::<SpeechCommit>(),
        SPEECH_COMMIT_QUEUE_BYTES as usize,
        2 * identity,
        2 * text * std::mem::size_of::<(usize, char)>(),
        2 * text,
        2 * MAXIMUM_COMMITTED_SEGMENTS * (slot + 2 * text + identity),
    ]
    .into_iter()
    .try_fold(0usize, |total, bytes| {
        total
            .checked_add(bytes)
            .ok_or_else(|| "speech commitment backing overflow".into())
    })
}

impl SpeechCommit {
    pub(super) fn prepare(
        partitions: &[BodyPlotPlan],
        maps: &[KernelIdentityMap],
    ) -> Result<Option<Self>, String> {
        let mut selected = partitions
            .iter()
            .flat_map(|part| &part.plan.fragments)
            .flat_map(|fragment| {
                fragment
                    .placements
                    .iter()
                    .filter(|gear| supports(gear))
                    .map(move |gear| (fragment, gear))
            });
        let Some((fragment, gear)) = selected.next() else {
            return Ok(None);
        };
        if selected.next().is_some() {
            return Err("funded Body requires one speech commitment route".into());
        }
        let node = maps
            .iter()
            .find(|map| map.plan_id == fragment.plan_id && map.fragment_id == fragment.fragment_id)
            .and_then(|map| map.node_for_placement(&gear.placement_id))
            .ok_or("speech commitment has no exact lowered node")?;
        Ok(Some(Self {
            reserved_bytes: backing_bytes(gear)?,
            node,
            host: super::super::generated_speech_commit_back::GeneratedSpeechCommitHost::from_placement(gear)?,
        }))
    }

    pub(super) fn dispatch(
        &mut self,
        scheduler: &mut InstalledScheduler,
        operation: &LoweredHostCall,
        request: HostCallRequest,
    ) -> Result<(), String> {
        if request.node != self.node {
            return Err("speech commitment call differs from its selected node".into());
        }
        let input = scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("speech commitment input: {error:?}"))?;
        let output = self
            .host
            .execute(operation.contract_id.as_str(), input)?
            .map(|bytes| scheduler.store_host_value(bytes))
            .transpose()
            .map_err(|error| format!("speech commitment output: {error:?}"))?
            .map(|value| BoundedValueRef::new(value, operation.binding.maximum_output_bytes))
            .transpose()
            .map_err(|error| format!("speech commitment output extent: {error:?}"))?;
        scheduler
            .complete_host_call(
                request.node,
                request.request,
                HostCallOutcome {
                    disposition: HostCallDisposition::Completed,
                    output,
                    failure: None,
                },
            )
            .map_err(|error| format!("speech commitment completion: {error:?}"))
    }

    pub(super) fn cancel(&mut self, node: NodeId) -> Result<(), String> {
        if self.node != node {
            return Err("speech commitment cancellation differs from its selected node".into());
        }
        self.host.cancel();
        Ok(())
    }
}
