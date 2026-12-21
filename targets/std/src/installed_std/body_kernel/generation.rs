//! One funded streaming model route on the ordinary Body kernel.
use super::*;
use crate::hosted_local_model::HostedLocalModelAdapter;
use conduit_core::PlannedGear;
use conduit_kernel::scheduler::HostCallCancellation;

pub(super) struct Generation<'a> {
    selected: &'a PlannedGear,
    node: conduit_kernel::NodeId,
    host: super::super::local_model_pending::InstalledLocalModelHost<'a>,
    output: Vec<u8>,
}

pub(super) fn supports(gear: &PlannedGear) -> bool {
    gear.kind_id.as_str() == conduit_ai::LLM_STREAM_GENERATE_TURNS_KIND
        && gear.implementation_id.as_str() == conduit_ai::LOCAL_MODEL_IMPLEMENTATION
}

fn output_bound(gear: &PlannedGear) -> Result<usize, String> {
    super::super::local_model_back::validate(gear)?;
    let bound = gear.host_calls[0].maximum_output_bytes as usize;
    if !(1..=conduit_ai::MAXIMUM_LLM_OUTPUT_BYTES as usize).contains(&bound) {
        return Err("Body generation output extent differs from the selected Host Call".into());
    }
    Ok(bound)
}

pub(super) fn backing_bytes(gear: &PlannedGear) -> Result<usize, String> {
    // Retained play identity and one reusable Host Call output buffer.
    output_bound(gear)?
        .checked_add(conduit_ai::MAXIMUM_GENERATED_TURN_EVENT_BYTES)
        .and_then(|n| n.checked_add(std::mem::size_of::<Generation<'_>>() + 128))
        .ok_or_else(|| "Body generation backing overflow".into())
}

impl<'a> Generation<'a> {
    pub(super) fn prepare(
        partitions: &'a [BodyPlotPlan],
        maps: &[KernelIdentityMap],
        play: &conduit_core::ActivePlayId,
        adapter: Option<&'a mut (dyn HostedLocalModelAdapter + 'static)>,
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
        if selected.next().is_some() || play.as_str().len() > 128 {
            return Err("funded Body needs one bounded streaming generation route".into());
        }
        let node = maps
            .iter()
            .find(|map| map.fragment_id == fragment.fragment_id && map.plan_id == fragment.plan_id)
            .and_then(|map| map.node_for_placement(&gear.placement_id))
            .ok_or("Body generation has no exact lowered node")?;
        let adapter = adapter.ok_or("Body generation has no selected model provider")?;
        if !adapter
            .offer()
            .capability_offers()
            .map_err(|error| format!("{error:?}"))?
            .iter()
            .any(|offer| {
                offer.kind_id == gear.kind_id
                    && offer.implementation.artifact_id == gear.artifact_id
                    && offer.capability_id == gear.capability_id
            })
        {
            return Err("Body generation differs from the installed provider offer".into());
        }
        Ok(Some(Self {
            selected: gear,
            node,
            output: Vec::with_capacity(output_bound(gear)?),
            host: super::super::local_model_pending::InstalledLocalModelHost::prepare(
                Some(adapter),
                std::slice::from_ref(gear),
                play.as_str(),
            )?,
        }))
    }

    pub(super) fn retained_backing_bytes(&self) -> Result<usize, String> {
        std::mem::size_of::<Self>()
            .checked_add(self.output.capacity())
            .and_then(|n| n.checked_add(self.host.play_capacity()))
            .ok_or_else(|| "Body generation retained backing overflow".into())
    }

    pub(super) fn is_pending(&self) -> bool {
        self.host.is_pending()
    }

    pub(super) fn poll(
        &mut self,
        scheduler: &mut InstalledScheduler,
        stopped: impl Fn() -> bool,
    ) -> Result<(), String> {
        self.host.poll(
            scheduler,
            std::slice::from_ref(self.selected),
            &mut self.output,
            stopped,
        )
    }

    pub(super) fn cancel(&mut self, cancellation: HostCallCancellation) {
        self.host.cancel(cancellation);
    }

    pub(super) fn dispatch(
        &mut self,
        scheduler: &mut InstalledScheduler,
        operation: &LoweredHostCall,
        request: HostCallRequest,
    ) -> Result<(), String> {
        if request.node != self.node
            || operation.binding.maximum_output_bytes
                != self.selected.host_calls[0].maximum_output_bytes
        {
            return Err("Body generation Host Call differs from its prepared route".into());
        }
        let input = scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("Body generation input: {error:?}"))?;
        let maximum = operation.binding.maximum_output_bytes;
        let Some(completion) =
            self.host
                .execute(request, maximum, self.selected, input, &mut self.output)?
        else {
            return Ok(());
        };
        let output = if completion.has_output() {
            let value = scheduler
                .store_host_value(&self.output)
                .map_err(|error| format!("Body generation output: {error:?}"))?;
            Some(
                BoundedValueRef::new(value, maximum)
                    .map_err(|error| format!("Body generation output extent: {error:?}"))?,
            )
        } else {
            None
        };
        scheduler
            .complete_host_call(request.node, request.request, completion.outcome(output))
            .map_err(|error| format!("Body generation completion: {error:?}"))
    }
}
