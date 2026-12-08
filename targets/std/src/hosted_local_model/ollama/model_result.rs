//! Construct typed results and charge the generation worker for their owned identities.
use super::{run_identity, wire_buffer, LocalModelAdapterTerminal, OllamaLocalModelAdapter};
use conduit_ai::{
    LlmWorkBounds, ModelDerivedResult, ModelResultDisposition, ModelResultProvenance,
    ModelWorkAccounting,
};
use conduit_core::PlannedGear;

fn implementation_identity_bytes(content_identity: &str) -> usize {
    conduit_ai::LOCAL_MODEL_IMPLEMENTATION.len() + 1 + content_identity.len()
}

#[cfg(target_os = "linux")]
pub(super) fn generation_result_metadata_bytes(owner: &OllamaLocalModelAdapter) -> usize {
    conduit_ai::GENERATED_RESULT_VALUE_KIND.len()
        + implementation_identity_bytes(&owner.offer.identity.model_content_identity)
        + run_identity::identity_bytes("request")
        + run_identity::identity_bytes("run")
}

impl OllamaLocalModelAdapter {
    pub(super) fn finish_model_result(
        &mut self,
        placement: &PlannedGear,
        input_bytes: usize,
        payload: Vec<u8>,
        truncated: bool,
        work_units: u64,
        maximum_output_bytes: u64,
        output: &mut Vec<u8>,
    ) -> LocalModelAdapterTerminal {
        let sequence = self.next_request_sequence;
        self.next_request_sequence = self.next_request_sequence.saturating_add(1);
        let kind = placement.kind_id.as_str();
        let owned_contract;
        let (payload_kind, bounds) = if kind == conduit_ai::LLM_GENERATE_FLOW_KIND {
            (
                conduit_ai::GENERATED_RESULT_VALUE_KIND,
                LlmWorkBounds::reviewed_default(),
            )
        } else {
            owned_contract = match conduit_ai::llm_contract(kind) {
                Some(contract) => contract,
                None => return LocalModelAdapterTerminal::Refused,
            };
            (
                owned_contract.result_payload_kind.as_str(),
                owned_contract.bounds,
            )
        };
        let mut implementation_identity = String::with_capacity(implementation_identity_bytes(
            &self.offer.identity.model_content_identity,
        ));
        implementation_identity.push_str(conduit_ai::LOCAL_MODEL_IMPLEMENTATION);
        implementation_identity.push('/');
        implementation_identity.push_str(&self.offer.identity.model_content_identity);
        let result = ModelDerivedResult {
            provenance: ModelResultProvenance::ModelDerived,
            payload_kind: payload_kind.into(),
            accounting: ModelWorkAccounting {
                input_bytes: input_bytes as u64,
                context_items: 1,
                output_bytes: payload.len() as u64,
                work_units,
                history_items: 0,
            },
            payload,
            implementation_identity,
            request_identity: run_identity::identity("request", placement, sequence),
            run_identity: run_identity::identity("run", placement, sequence),
            confidence: None,
            disposition: if truncated {
                ModelResultDisposition::Truncated
            } else {
                ModelResultDisposition::Produced
            },
            determinism: self.offer.determinism,
        };
        if result.validate_bounds(payload_kind, bounds).is_err() {
            return LocalModelAdapterTerminal::Failed;
        }
        if !wire_buffer::serialize_result(
            output,
            maximum_output_bytes as usize,
            &result,
            self.generation_transport.is_some(),
        ) {
            return LocalModelAdapterTerminal::Failed;
        }
        if truncated {
            LocalModelAdapterTerminal::Truncated
        } else {
            LocalModelAdapterTerminal::Produced
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::hosted_local_model::ollama::{
        generation_transport::Transport,
        work_budget::tests::{finite_adapter_fixture, placement},
    };

    #[test]
    fn generation_result_construction_matches_the_metadata_charge() {
        let mut adapter = finite_adapter_fixture();
        adapter.generation_transport = Some(Transport::prepare(&adapter.endpoint).unwrap());
        let mut flow = placement();
        flow.kind_id = conduit_ai::LLM_GENERATE_FLOW_KIND.into();
        let payload = b"steady";
        let mut buffer = Vec::with_capacity(4096);
        let address = buffer.as_ptr();
        let charge = generation_result_metadata_bytes(&adapter);
        let first_sequence = adapter.next_request_sequence;
        for (sequence, truncated) in [false, true].into_iter().enumerate() {
            let input = payload.to_vec();
            let probe = crate::allocation_probe::begin();
            let terminal =
                adapter.finish_model_result(&flow, 12, input, truncated, 30, 4096, &mut buffer);
            assert_eq!(probe.finish_bytes(), charge);
            assert_eq!(buffer.as_ptr(), address);
            assert_eq!(
                terminal,
                if truncated {
                    LocalModelAdapterTerminal::Truncated
                } else {
                    LocalModelAdapterTerminal::Produced
                }
            );
            let result: ModelDerivedResult = serde_json::from_slice(&buffer).unwrap();
            let contract = conduit_ai::llm_contract(flow.kind_id.as_str()).unwrap();
            assert!(result.validate(&contract).is_ok());
            assert_eq!(result.payload, payload);
            assert_eq!(result.accounting.work_units, 30);
            assert_eq!(
                result.run_identity,
                run_identity::identity("run", &flow, first_sequence + sequence as u64)
            );
            assert_eq!(
                result.request_identity,
                run_identity::identity("request", &flow, first_sequence + sequence as u64)
            );
        }
    }
}
