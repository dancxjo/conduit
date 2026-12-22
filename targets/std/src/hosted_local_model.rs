//! Explicit initialized local-model adapter below portable L0 semantics.

use conduit_core::PlannedGear;

/// Minimum physical byte budget for an offer returned by resource_offers.
pub fn resource_bytes(resource: &conduit_core::ResourceOffer) -> u64 {
    let scale = match resource.class_id.as_str() {
        conduit_ai::LOCAL_MODEL_MEMORY_RESOURCE => 1024 * 1024,
        conduit_ai::LOCAL_MODEL_QUEUE_KIB_RESOURCE => 1024,
        _ => 1,
    };
    u64::from(resource.capacity_units) * scale
}

mod cost_observation;
mod execution_report;
pub use execution_report::{BoundModelExecution, ModelExecutionReport};
mod ollama;
mod runtime_state;
pub use cost_observation::{LocalModelExecutionSample, ModelCostSampler, ModelCostSamplingPolicy};
pub use runtime_state::{LocalModelRuntimeState, ModelResidencyState};
pub(crate) mod ollama_present;
mod ollama_stream;
mod ollama_vision;
pub use conduit_ai::{LocalModelKindProfile, MAXIMUM_LOCAL_MODEL_IDENTITY_BYTES};
pub use ollama::{
    sample_ollama_runtime, OllamaDiscovery, OllamaLocalModelAdapter, DEFAULT_OLLAMA_ENDPOINT,
};
pub use ollama_present::finite_face_wording_presenter_policy;
pub use ollama_vision::{HostedVisualModelAdapter, OllamaVisualModelAdapter, VisualModelOutput};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalModelAdapterTerminal {
    Produced,
    Truncated,
    Refused,
    Failed,
    /// The selected hosted transport exhausted its finite request deadline.
    TimedOut,
    /// The selected transport's admitted raw response ceiling was exceeded.
    ResponseBoundExceeded,
    Cancelled,
    ProviderLost,
    InvalidStructuredResult,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamingChunkDisposition {
    Accepted,
    Backpressured,
    Cancel,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalModelStreamStep {
    Chunk(conduit_ai::GeneratedTextChunk),
    Terminal(conduit_ai::GeneratedTextFlowEvidence),
}

pub trait HostedLocalModelAdapter: Send {
    fn offer(&self) -> &conduit_ai::LocalModelOffer;

    /// Prepare bounded effect storage before Play. This never advances a Gear.
    fn prepare_background_generation(&mut self, _placements: &[PlannedGear]) -> Result<(), String> {
        Ok(())
    }

    /// None leaves the exact kernel Host Call pending; it creates no new request.
    fn begin_generation(
        &mut self,
        placement: &PlannedGear,
        input: &[u8],
        output: &mut Vec<u8>,
    ) -> Option<LocalModelAdapterTerminal> {
        Some(self.execute(placement, input, output))
    }
    fn poll_generation(&mut self, _output: &mut Vec<u8>) -> Option<LocalModelAdapterTerminal> {
        Some(LocalModelAdapterTerminal::ProviderLost)
    }
    fn cancel_generation(&mut self) {}

    /// Refresh provider availability without changing the stable offer.
    fn current_pool_health(&self) -> conduit_core::PoolRealizationHealth {
        conduit_core::PoolRealizationHealth::Unavailable
    }

    /// Preparation/background sampling only; never called by kernel stepping.
    fn current_runtime_state(&self) -> Result<LocalModelRuntimeState, String> {
        Ok(LocalModelRuntimeState::unknown())
    }

    fn execute(
        &mut self,
        placement: &PlannedGear,
        input: &[u8],
        output: &mut Vec<u8>,
    ) -> LocalModelAdapterTerminal;

    fn execute_stream(
        &mut self,
        _placement: &PlannedGear,
        _input: &[u8],
        _sink: &mut dyn FnMut(&conduit_ai::GeneratedTextChunk) -> StreamingChunkDisposition,
    ) -> conduit_ai::GeneratedTextFlowEvidence {
        conduit_ai::GeneratedTextFlowEvidence::new(
            0,
            0,
            conduit_ai::GeneratedTextFlowTerminal::ProviderLost,
            false,
        )
        .unwrap()
    }

    fn execute_stream_step(
        &mut self,
        _placement: &PlannedGear,
        _input: &[u8],
    ) -> LocalModelStreamStep {
        LocalModelStreamStep::Terminal(
            conduit_ai::GeneratedTextFlowEvidence::new(
                0,
                0,
                conduit_ai::GeneratedTextFlowTerminal::ProviderLost,
                false,
            )
            .unwrap(),
        )
    }

    /// None retains the caller's existing stream Host Call while waiting
    /// for a chunk or terminal event.
    fn begin_stream_step(
        &mut self,
        placement: &PlannedGear,
        input: &[u8],
    ) -> Option<LocalModelStreamStep> {
        Some(self.execute_stream_step(placement, input))
    }

    fn poll_stream_step(&mut self) -> Option<LocalModelStreamStep> {
        None
    }

    fn poll_selected_stream_step(
        &mut self,
        _placement: &conduit_core::PlacementId,
    ) -> Option<LocalModelStreamStep> {
        self.poll_stream_step()
    }

    fn cancel_selected_stream(&mut self, _placement: &conduit_core::PlacementId) {
        self.cancel_stream();
    }

    fn cancel_stream(&mut self) {}
}

fn memory_offer(limits: &conduit_ai::LocalModelLimits) -> conduit_core::ResourceOffer {
    conduit_core::resource_offer(
        "std/local-model-memory",
        conduit_ai::LOCAL_MODEL_MEMORY_RESOURCE,
        limits.admitted_memory_mib,
    )
}

/// Exact pools required by the reviewed local model at IMAGE preparation.
pub fn resource_offers(limits: &conduit_ai::LocalModelLimits) -> Vec<conduit_core::ResourceOffer> {
    vec![
        memory_offer(limits),
        conduit_core::compute_resource_offer(
            "std/local-model-compute",
            conduit_ai::LOCAL_MODEL_COMPUTE_RESOURCE,
            limits.compute.maximum_lanes,
            conduit_core::ComputePoolContract {
                protected_preemption: None,
                service_guarantee: conduit_core::ComputeServiceGuarantee::Shared,
                architecture_base_id: conduit_core::ArchitectureBaseId::from(
                    "std/hosted-compute@1",
                ),
                architecture_base_kind: conduit_core::ArchitectureBaseKind::HostedOs,
                topology_groups: Vec::new(),
            },
        ),
        conduit_core::resource_offer(
            "std/local-model-inference-slots",
            conduit_ai::LOCAL_MODEL_INFERENCE_SLOT_RESOURCE,
            u32::from(limits.maximum_in_flight),
        ),
        conduit_core::resource_offer(
            "std/local-model-queue-items",
            conduit_ai::LOCAL_MODEL_QUEUE_ITEM_RESOURCE,
            u32::from(limits.maximum_queue_items),
        ),
        conduit_core::resource_offer(
            "std/local-model-queue-kib",
            conduit_ai::LOCAL_MODEL_QUEUE_KIB_RESOURCE,
            limits.maximum_queue_bytes.div_ceil(1024),
        ),
    ]
}

#[cfg(test)]
mod tests;
