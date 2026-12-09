//! Explicit initialized local-model adapter below portable L0 semantics.

use conduit_core::PlannedGear;

mod cost_observation;
mod ollama;
mod runtime_state;
pub use cost_observation::{LocalModelExecutionSample, ModelCostSampler, ModelCostSamplingPolicy};
pub use runtime_state::{LocalModelRuntimeState, ModelResidencyState};
pub(crate) mod ollama_present;
mod ollama_stream;
mod ollama_vision;
pub use conduit_ai::{LocalModelKindProfile, MAXIMUM_LOCAL_MODEL_IDENTITY_BYTES};
pub use ollama::{
    DEFAULT_OLLAMA_ENDPOINT, OllamaDiscovery, OllamaLocalModelAdapter, sample_ollama_runtime,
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

    /// The retained member can transfer shared custody of the exact placement
    /// table. Existing adapters can prepare from a borrowed slice as before.
    fn prepare_shared_background_generation(
        &mut self,
        placements: &std::sync::Arc<Vec<PlannedGear>>,
    ) -> Result<(), String> {
        self.prepare_background_generation(placements)
    }

    #[doc(hidden)]
    fn selected_ollama(&mut self) -> Option<&mut OllamaLocalModelAdapter> {
        None
    }

    fn release_shared_background_generation(
        &mut self,
        _placements: &std::sync::Arc<Vec<PlannedGear>>,
        pending: bool,
    ) -> Result<(), String> {
        if pending {
            self.cancel_generation();
        }
        self.prepare_background_generation(&[])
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

    /// Launch or poll one chunk for the exact dispatched streaming Host Call.
    /// None keeps the kernel call pending.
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

    fn cancel_stream(&mut self) {}
}

pub(crate) fn resource_offers(
    limits: &conduit_ai::LocalModelLimits,
) -> Vec<conduit_core::ResourceOffer> {
    vec![
        conduit_core::resource_offer(
            "std/local-model-memory",
            conduit_ai::LOCAL_MODEL_MEMORY_RESOURCE,
            limits.admitted_memory_mib,
        ),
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
