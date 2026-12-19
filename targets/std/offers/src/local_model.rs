//! Shared identity of the hosted implementation and its checked Make declaration.
pub use conduit_ai::{
    llm_contract, LLM_GENERATE_REPLY_EVENTS_KIND, LLM_STREAM_GENERATE_KIND,
    LOCAL_MODEL_COMPUTE_RESOURCE, LOCAL_MODEL_IMPLEMENTATION, LOCAL_MODEL_INFERENCE_SLOT_RESOURCE,
    LOCAL_MODEL_MEMORY_RESOURCE, LOCAL_MODEL_OPERATION, LOCAL_MODEL_QUEUE_ITEM_RESOURCE,
    LOCAL_MODEL_QUEUE_KIB_RESOURCE, LOCAL_MODEL_REPLY_EVENTS_IMPLEMENTATION,
};

pub fn local_model_stream_contract() -> conduit_ai::LlmSemanticContract {
    conduit_ai::llm_contract(LLM_STREAM_GENERATE_KIND)
        .expect("catalogued streaming local-model contract")
}

pub const LOCAL_MODEL_IMAGE_BASE: &str = "compute/ollama";
pub const LOCAL_MODEL_IMAGE_DRIVER: &str = "std/ollama-generation-provider@1";
