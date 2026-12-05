//! Scratch used by the exact lowered remote Host Calls.
use super::LoweredPlanFragment;

pub(super) fn output_buffer_sizes(lowered: &LoweredPlanFragment) -> (usize, usize) {
    let mut text_bytes = 0;
    let mut model_bytes = 0;
    for call in &lowered.host_calls {
        match call.contract_id.as_str() {
            conduit_std_offers::TEXT_UPPER_HOST_CALL_CONTRACT
            | conduit_std_offers::COMMITTED_TURN_TO_TEXT_OPERATION
            | conduit_std_offers::MODEL_RESULT_TO_TEXT_OPERATION
            | conduit_std_offers::GENERATED_CHUNK_TO_TEXT_OPERATION => {
                text_bytes = super::super::contract::MAX_TEXT_BYTES as usize;
            }
            conduit_ai::LOCAL_MODEL_OPERATION => {
                model_bytes = conduit_ai::MAXIMUM_MODEL_RESULT_ENVELOPE_BYTES as usize;
            }
            _ => {}
        }
    }
    (text_bytes, model_bytes)
}
