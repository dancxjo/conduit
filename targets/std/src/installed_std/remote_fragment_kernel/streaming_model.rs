//! Retain one admitted remote model stream without blocking a member turn.
use super::super::model_host::{self, ModelHostCompletion};
use super::*;
use crate::hosted_local_model::HostedLocalModelAdapter;
use conduit_kernel::{scheduler::HostCallCancellation, NodeId};

type ModelAdapter = dyn HostedLocalModelAdapter + 'static;

#[derive(Default)]
pub(super) struct StreamWork {
    node: Option<NodeId>,
    pending: Option<(HostCallRequest, u32)>,
}

impl InstalledRemoteFragment {
    pub(crate) fn begin_member_model_stream(
        &mut self,
        request: HostCallRequest,
        adapter: Option<&mut ModelAdapter>,
        stopped: impl Fn() -> bool,
    ) -> Result<bool, String> {
        let placement = self
            .placements
            .get(usize::from(request.node.0))
            .ok_or("remote stream has no selected placement")?;
        if !conduit_ai::is_streaming_generation_kind(placement.kind_id.as_str()) {
            return Ok(false);
        }
        let work = self.host_request_view(request)?;
        if work.contract_id.as_str() != conduit_ai::LOCAL_MODEL_OPERATION {
            return Ok(false);
        }
        super::super::local_model_back::validate(placement)?;
        let maximum_output_bytes = work.maximum_output_bytes;
        let Some(adapter) = adapter else {
            self.complete_host_call(request, ModelHostCompletion::Refused.outcome(None))?;
            return Ok(true);
        };
        let offered = adapter
            .offer()
            .capability_offers()
            .map_err(|error| format!("remote stream provider offer: {error:?}"))?
            .iter()
            .any(|offer| {
                offer.kind_id == placement.kind_id
                    && offer.implementation.artifact_id == placement.artifact_id
            });
        if !offered
            || self.model_stream.pending.is_some()
            || self
                .model_stream
                .node
                .is_some_and(|node| node != request.node)
        {
            self.complete_host_call(request, ModelHostCompletion::Refused.outcome(None))?;
            return Ok(true);
        }
        let step = adapter.begin_stream_step(placement, work.input);
        self.model_stream.node = Some(request.node);
        if let Some(step) = step {
            self.model_output_buffer.clear();
            let completion = model_host::finish_stream_step(step, &mut self.model_output_buffer);
            self.finish_member_model_stream(
                request,
                maximum_output_bytes,
                completion,
                adapter,
                stopped(),
            )?;
        } else {
            self.model_stream.pending = Some((request, maximum_output_bytes));
        }
        Ok(true)
    }

    pub(crate) fn poll_member_model_stream(
        &mut self,
        adapter: Option<&mut ModelAdapter>,
        stopped: impl Fn() -> bool,
    ) -> Result<bool, String> {
        let Some((request, maximum_output_bytes)) = self.model_stream.pending else {
            return Ok(false);
        };
        let Some(adapter) = adapter else {
            self.model_stream = StreamWork::default();
            self.complete_host_call(request, ModelHostCompletion::ProviderLost.outcome(None))?;
            return Ok(true);
        };
        let placement = self
            .placements
            .get(usize::from(request.node.0))
            .ok_or("pending remote stream lost its selected placement")?;
        let Some(step) = adapter.poll_selected_stream_step(&placement.placement_id) else {
            return Ok(false);
        };
        self.model_stream.pending = None;
        self.model_output_buffer.clear();
        let completion = model_host::finish_stream_step(step, &mut self.model_output_buffer);
        self.finish_member_model_stream(
            request,
            maximum_output_bytes,
            completion,
            adapter,
            stopped(),
        )?;
        Ok(true)
    }

    pub(crate) fn cancel_member_model_stream(&mut self, adapter: Option<&mut ModelAdapter>) {
        if let Some(node) = self.model_stream.node.take() {
            if let Some((adapter, placement)) =
                adapter.zip(self.placements.get(usize::from(node.0)))
            {
                adapter.cancel_selected_stream(&placement.placement_id);
            }
        }
        self.model_stream.pending = None;
    }

    pub(crate) fn cancel_pending_member_model_stream(
        &mut self,
        cancellation: HostCallCancellation,
        adapter: Option<&mut ModelAdapter>,
    ) -> Result<bool, String> {
        let Some((request, _)) = self.model_stream.pending else {
            return Ok(false);
        };
        if request.node != cancellation.node
            || request.call != cancellation.call
            || request.request != cancellation.request
        {
            return Ok(false);
        }
        self.cancel_member_model_stream(adapter);
        self.complete_host_call(request, ModelHostCompletion::Cancelled.outcome(None))?;
        Ok(true)
    }

    fn finish_member_model_stream(
        &mut self,
        request: HostCallRequest,
        maximum_output_bytes: u32,
        completion: ModelHostCompletion,
        adapter: &mut ModelAdapter,
        stopped: bool,
    ) -> Result<(), String> {
        let completion = if stopped {
            ModelHostCompletion::Cancelled
        } else if completion.has_output()
            && self.model_output_buffer.len() > maximum_output_bytes as usize
        {
            ModelHostCompletion::InvalidStructuredResult
        } else {
            completion
        };
        let output = if completion.has_output() {
            let value = self
                .scheduler
                .store_host_value(&self.model_output_buffer)
                .map_err(|error| format!("store remote model stream chunk: {error:?}"))?;
            Some(
                BoundedValueRef::new(value, maximum_output_bytes)
                    .map_err(|error| format!("bound remote model stream chunk: {error:?}"))?,
            )
        } else {
            self.cancel_member_model_stream(Some(adapter));
            None
        };
        self.complete_host_call(request, completion.outcome(output))
    }
}
