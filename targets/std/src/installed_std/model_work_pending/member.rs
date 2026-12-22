//! One exclusively reserved adapter follows its admitted fragment. Reuse
//! the ordinary pending request and terminal rules across member turns.
use super::*;
use crate::{hosted_model_infer::*, InstalledRemoteFragment, RunControl};
use conduit_core::PlanFragment;
type Owner = Box<dyn HostedModelWorkAdapter>;

pub(crate) struct MemberInference {
    host: InstalledModelWorkHost<Owner>,
    placement: PlannedGear,
    node: usize,
    output: Vec<u8>,
}

impl MemberInference {
    pub(crate) fn prepare(
        fragment: &PlanFragment,
        adapter: &mut Option<Owner>,
    ) -> Result<Option<Self>, String> {
        let mut gears = fragment
            .placements
            .iter()
            .enumerate()
            .filter(|(_, gear)| gear.implementation_id.as_str() == MODEL_INFER_IMPLEMENTATION);
        let Some((node, placement)) = gears.next() else {
            return Ok(None);
        };
        if gears.next().is_some() {
            return Err("member inference requires one reserved adapter per placement".into());
        }
        let owner = adapter
            .as_ref()
            .ok_or("member inference provider missing")?;
        if owner.capability_offer().capability_id != placement.capability_id {
            return Err("member inference provider differs from planned capability".into());
        }
        Ok(Some(Self {
            placement: placement.clone(),
            node,
            output: Vec::with_capacity(MODEL_INFER_MAXIMUM_BYTES as usize),
            host: InstalledModelWorkHost {
                adapter: adapter.take(),
                pending: None,
                last_request: None,
            },
        }))
    }
    pub(crate) fn stop(&mut self) {
        self.host.cancel_all();
    }
    pub(crate) fn cancel(&mut self, cancellation: HostCallCancellation) -> bool {
        if !self
            .host
            .last_request
            .is_some_and(|r| matches(r, cancellation))
        {
            return false;
        }
        self.host.cancel(cancellation);
        true
    }
    pub(crate) fn release(mut self) -> Option<Owner> {
        if self.host.is_pending() {
            self.stop();
        }
        self.host.adapter.take()
    }
    pub(crate) fn begin(
        &mut self,
        runtime: &mut InstalledRemoteFragment,
        request: HostCallRequest,
        control: &RunControl,
    ) -> Result<bool, String> {
        if usize::from(request.node.0) != self.node {
            return Ok(false);
        }
        let work = runtime.host_request_view(request)?;
        if work.contract_id.as_str() != MODEL_INFER_OPERATION {
            return Err("member inference request differs from selected contract".into());
        }
        let maximum = work.maximum_output_bytes;
        let completion = self.host.execute(
            request,
            maximum,
            &self.placement,
            work.input,
            &mut self.output,
        )?;
        if control.stop_requested() {
            self.stop();
            return Ok(true);
        }
        if let Some(completion) = completion {
            let output = if completion.has_output() {
                if self.output.len() > maximum as usize {
                    self.stop();
                    runtime.complete_host_call(request, Completion::Failed.outcome(None))?;
                    return Ok(true);
                }
                Some(runtime.store_host_value(&self.output)?)
            } else {
                None
            };
            runtime.complete_host_call(request, completion.outcome(output))?;
        }
        Ok(true)
    }
    pub(crate) fn poll(
        &mut self,
        runtime: &mut InstalledRemoteFragment,
        control: &RunControl,
    ) -> Result<bool, String> {
        self.host
            .poll(runtime.model_scheduler(), &mut self.output, || {
                control.stop_requested()
            })
    }
}
