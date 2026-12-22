//! The existing bounded generation worker serving an exact resident Body Gear.

use super::*;
use crate::hosted_local_model::HostedLocalModelAdapter;
use crate::installed_std::{local_model_back, local_model_pending::InstalledLocalModelHost};
use conduit_core::PlannedGear;
use conduit_kernel::{scheduler::HostCallCancellation, NodeId};

pub(super) struct Session<'a> {
    node: NodeId,
    gear: PlannedGear,
    host: InstalledLocalModelHost<'a>,
    output: Vec<u8>,
}

pub(super) fn supports(operation: &LoweredHostCall) -> bool {
    operation.contract_id.as_str() == conduit_ai::LOCAL_MODEL_OPERATION
        && operation.maximum_in_flight == 1
        && operation
            .target_kind
            .as_ref()
            .is_some_and(|kind| supports_kind(kind.as_str()))
}

fn supports_kind(kind: &str) -> bool {
    matches!(
        kind,
        conduit_ai::LLM_GENERATE_FLOW_KIND | conduit_ai::LLM_STREAM_REPLIES_KIND
    )
}

impl<'a> BodyKernel<'a> {
    pub(crate) fn prepare_local_generation(
        &mut self,
        plots: &[BodyPlotPlan],
        play: &str,
        adapter: Option<&'a mut (dyn HostedLocalModelAdapter + 'static)>,
    ) -> Result<(), String> {
        let mut placements = plots
            .iter()
            .flat_map(|plot| &plot.plan.fragments)
            .flat_map(|fragment| fragment.placements.iter().map(move |gear| (fragment, gear)))
            .filter(|(_, gear)| supports_kind(gear.kind_id.as_str()));
        let Some((fragment, gear)) = placements.next() else {
            return Ok(());
        };
        if placements.next().is_some() {
            return Err("Body local generation requires one selected Gear".into());
        }
        let adapter = adapter.ok_or("Body local generation has no installed provider")?;
        local_model_back::validate(gear)?;
        let node = self
            .partitions
            .iter()
            .find(|part| {
                part.plan_id == fragment.plan_id && part.fragment_id == fragment.fragment_id
            })
            .and_then(|part| part.node_for_placement(&gear.placement_id))
            .ok_or("Body local generation placement was not lowered")?;
        let operation = self
            .operations
            .iter()
            .find(|operation| operation.node == node && supports(operation))
            .ok_or("Body local generation has no admitted operation")?;
        let output = Vec::with_capacity(operation.binding.maximum_output_bytes as usize);
        let host =
            InstalledLocalModelHost::prepare(Some(adapter), std::slice::from_ref(gear), play)?;
        self.local_generation = Some(Session {
            node,
            gear: gear.clone(),
            host,
            output,
        });
        Ok(())
    }
}

impl Session<'_> {
    pub(super) fn is_pending(&self) -> bool {
        self.host.is_pending()
    }

    pub(super) fn begin(
        &mut self,
        operation: &LoweredHostCall,
        request: HostCallRequest,
        scheduler: &mut InstalledScheduler,
    ) -> Result<(), String> {
        if self.node != request.node
            || operation.node != request.node
            || operation.call != request.call
            || request.input.admitted_bytes > operation.binding.maximum_input_bytes
            || self.host.is_pending()
        {
            return Err("Body local generation request differs from its planned operation".into());
        }
        let input = scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("Body local generation input: {error:?}"))?;
        let maximum = operation.binding.maximum_output_bytes;
        let Some(completion) =
            self.host
                .execute(request, maximum, &self.gear, input, &mut self.output)?
        else {
            return Ok(());
        };
        let value = if completion.has_output() {
            let stored = scheduler
                .store_host_value(&self.output)
                .map_err(|error| format!("Body local generation output: {error:?}"))?;
            Some(
                BoundedValueRef::new(stored, maximum)
                    .map_err(|error| format!("Body local generation bound: {error:?}"))?,
            )
        } else {
            None
        };
        scheduler
            .complete_host_call(request.node, request.request, completion.outcome(value))
            .map_err(|error| format!("complete Body local generation: {error:?}"))
    }

    pub(super) fn poll(
        &mut self,
        scheduler: &mut InstalledScheduler,
        stopped: impl Fn() -> bool,
    ) -> Result<(), String> {
        self.host.poll_with_placement(
            scheduler,
            |node| (node == self.node).then_some(&self.gear),
            &mut self.output,
            stopped,
        )
    }

    pub(super) fn cancel(
        &mut self,
        cancellation: HostCallCancellation,
        scheduler: &mut InstalledScheduler,
    ) -> Result<(), String> {
        if cancellation.node != self.node {
            return Err("Body local generation cancellation has a different Gear".into());
        }
        self.host.cancel(cancellation);
        scheduler
            .complete_host_call(
                cancellation.node,
                cancellation.request,
                HostCallOutcome {
                    disposition: HostCallDisposition::Cancelled,
                    output: None,
                    failure: None,
                },
            )
            .map_err(|error| format!("cancel Body local generation: {error:?}"))
    }
}
