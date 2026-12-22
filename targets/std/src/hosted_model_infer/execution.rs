//! Custody of one exact asynchronous invocation and its existing success boundary.
use super::*;
use crate::hosted_model_compute::{ModelComputeAdapterTerminal, ModelComputeInvocation};
use crate::hosted_model_work::{HostedModelWorkAdapter, ModelWorkTerminal};

#[derive(Clone, Copy)]
pub(super) struct PendingInference {
    request: [u8; 32],
    inputs: [u8; 32],
}

#[derive(Clone, Copy)]
pub(super) enum InferenceState {
    Ready,
    Pending(PendingInference),
    Cancelled,
    ProviderLost,
}

impl<A: ModelComputeAdapter + Send> HostedModelWorkAdapter for PreparedModelInfer<A> {
    fn output_residence(&self, port: &str) -> Option<&crate::hosted_model_work::OutputResidence> {
        if self.unloaded {
            return None;
        }
        self.adapter.output_residence(port)
    }

    fn capability_offer(&self) -> &CapabilityOffer {
        &self.capability
    }
    fn resource_offer(&self) -> &ResourceOffer {
        &self.resource
    }
    fn execute(
        &mut self,
        placement: &PlannedGear,
        input: &[u8],
        output: &mut Vec<u8>,
    ) -> ModelWorkTerminal {
        output.clear();
        match self.state {
            InferenceState::Cancelled => return ModelWorkTerminal::Cancelled,
            InferenceState::ProviderLost => return ModelWorkTerminal::ProviderLost,
            InferenceState::Pending(_) => return ModelWorkTerminal::Refused,
            InferenceState::Ready => {}
        }
        let [configuration] = placement.configuration.as_slice() else {
            return ModelWorkTerminal::Refused;
        };
        let ConfigurationValue::Structured(signature) = &configuration.value else {
            return ModelWorkTerminal::Refused;
        };
        if placement.capability_id != self.capability.capability_id
            || placement.artifact_id != self.capability.implementation.artifact_id
            || placement.implementation_id.as_str() != MODEL_INFER_IMPLEMENTATION
            || configuration.key != "signature"
            || placement.realization_properties != self.capability.realization_properties
            || self
                .capability
                .realization_properties
                .iter()
                .find(|p| p.profile() == &self.signature_profile)
                != Some(signature)
        {
            return ModelWorkTerminal::Refused;
        }
        if input.len() > self.pending_input.capacity() {
            return ModelWorkTerminal::MalformedInput;
        }
        self.pending_input.clear();
        self.pending_input.extend_from_slice(input);
        let Ok(inputs) = self.input_reader.read(&self.pending_input) else {
            return ModelWorkTerminal::MalformedInput;
        };
        let Ok(resource) = self
            .input_generation
            .as_ref()
            .map(|owner| owner.borrow())
            .transpose()
        else {
            return ModelWorkTerminal::Refused;
        };
        match self
            .signature_io
            .validate_inputs_with_resources(&inputs, resource.as_slice())
        {
            Ok(()) => {}
            Err(conduit_ai::ModelTensorIoRefusal::ResourceBinding) => {
                return ModelWorkTerminal::Refused
            }
            Err(_) => return ModelWorkTerminal::MalformedInput,
        }
        if self.model.input_symbols(&inputs).is_err() {
            return ModelWorkTerminal::MalformedInput;
        }
        let bytes = inputs.tensor_bytes();
        if bytes > self.maximum_input_bytes {
            return ModelWorkTerminal::Refused;
        }
        let Some(next) = self.next_request.checked_add(1) else {
            return ModelWorkTerminal::Refused;
        };
        let mut request = self.model.descriptor_identity();
        request[..4].copy_from_slice(&self.next_request.to_le_bytes());
        self.next_request = next;
        self.requirement.input_bytes = bytes;
        let pending = PendingInference {
            request,
            inputs: inputs.semantic_digest(),
        };
        let terminal = self.adapter.execute(ModelComputeInvocation {
            request_identity: request,
            artifact_identity: self.model.artifact().content_identity(),
            checkpoint_identity: None,
            requirement: &self.requirement,
            inputs,
            resource: resource.map(crate::hosted_model_compute::VerifiedModelInput),
        });
        let result = Completion {
            model: &self.model,
            requirement: &self.requirement,
            runtime: &self.runtime,
            input: &self.pending_input,
            input_reader: &mut self.input_reader,
            output_reader: &mut self.output_reader,
            signature_io: &mut self.signature_io,
            prepared_output: &mut self.prepared_output,
        }
        .finish(pending, terminal, output);
        self.record_completion(pending, result)
    }
    fn poll(&mut self, output: &mut Vec<u8>) -> ModelWorkTerminal {
        output.clear();
        let pending = match self.state {
            InferenceState::Cancelled => return ModelWorkTerminal::Cancelled,
            InferenceState::ProviderLost => return ModelWorkTerminal::ProviderLost,
            InferenceState::Ready => return ModelWorkTerminal::Failed,
            InferenceState::Pending(pending) => pending,
        };
        let terminal = self.adapter.poll();
        let result = Completion {
            model: &self.model,
            requirement: &self.requirement,
            runtime: &self.runtime,
            input: &self.pending_input,
            input_reader: &mut self.input_reader,
            output_reader: &mut self.output_reader,
            signature_io: &mut self.signature_io,
            prepared_output: &mut self.prepared_output,
        }
        .finish(pending, terminal, output);
        self.record_completion(pending, result)
    }
    fn cancel(&mut self) {
        if matches!(
            self.state,
            InferenceState::Cancelled | InferenceState::ProviderLost
        ) {
            return;
        }
        // Revoke publication before asking the backend to terminate its worker.
        self.state = InferenceState::Cancelled;
        self.pending_input.fill(0);
        self.pending_input.clear();
        let _ = self.adapter.cancel();
    }
    fn unload(&mut self) {
        self.retire();
    }
}

impl<A: ModelComputeAdapter> PreparedModelInfer<A> {
    fn record_completion(
        &mut self,
        pending: PendingInference,
        result: ModelWorkTerminal,
    ) -> ModelWorkTerminal {
        if result == ModelWorkTerminal::Pending {
            self.state = InferenceState::Pending(pending);
            return result;
        }
        // Loss ends this preparation, even when it arrives on the first call.
        // Actual teardown stays with explicit unload or Drop, outside polling.
        self.state = if result == ModelWorkTerminal::ProviderLost {
            self.pending_input.fill(0);
            InferenceState::ProviderLost
        } else {
            InferenceState::Ready
        };
        self.pending_input.clear();
        result
    }

    fn retire(&mut self) {
        if self.unloaded {
            return;
        }
        self.unloaded = true;
        if !matches!(self.state, InferenceState::Cancelled) {
            self.state = InferenceState::ProviderLost;
        }
        self.pending_input.fill(0);
        self.pending_input.clear();
        let _ = self.adapter.unload();
        self.input_generation = None;
    }
}
impl<A: ModelComputeAdapter> Drop for PreparedModelInfer<A> {
    fn drop(&mut self) {
        self.retire();
    }
}

struct Completion<'a> {
    model: &'a ModelCustody,
    requirement: &'a ModelComputeRequirement,
    runtime: &'a conduit_ai::ModelComputeRuntimeIdentity,
    input: &'a [u8],
    input_reader: &'a mut conduit_data::PreparedNamedTensorBundleView,
    output_reader: &'a mut conduit_data::PreparedNamedTensorBundleView,
    signature_io: &'a mut conduit_ai::PreparedModelTensorIo,
    prepared_output: &'a mut Option<conduit_data::PreparedNamedTensorBundleOutput>,
}
impl Completion<'_> {
    fn finish(
        &mut self,
        pending: PendingInference,
        terminal: ModelComputeAdapterTerminal<'_>,
        output: &mut Vec<u8>,
    ) -> ModelWorkTerminal {
        use ModelComputeAdapterTerminal as Terminal;
        let (result, staged) = match terminal {
            Terminal::Produced(result) => (result, None),
            Terminal::Staged {
                execution,
                port,
                candidate,
            } => (execution, Some((port, candidate))),
            Terminal::Pending => return ModelWorkTerminal::Pending,
            Terminal::Refused(_) => return ModelWorkTerminal::Refused,
            Terminal::Cancelled => return ModelWorkTerminal::Cancelled,
            Terminal::ProviderLost => return ModelWorkTerminal::ProviderLost,
            Terminal::TimedOut => return ModelWorkTerminal::TimedOut,
            Terminal::Failed => return ModelWorkTerminal::Failed,
        };
        let resource = staged
            .as_ref()
            .map(|(port, candidate)| conduit_ai::ModelOutputResource {
                port,
                encoded_reference: candidate.encoded_reference(),
                bytes: candidate.bytes(),
            });
        let Ok(inputs) = self.input_reader.read(self.input) else {
            return ModelWorkTerminal::Failed;
        };
        let Ok(outputs) = self.output_reader.read(result.outputs.encoded()) else {
            return ModelWorkTerminal::Failed;
        };
        let Ok(mut symbols) = self.model.input_symbols(&inputs) else {
            return ModelWorkTerminal::Failed;
        };
        if result.request_identity != pending.request
            || result.artifact_identity != self.model.artifact().content_identity()
            || result.runtime != self.runtime
            || self
                .model
                .imported_runtime()
                .is_some_and(|runtime| result.runtime != runtime)
            || result.inputs_identity != pending.inputs
            || inputs.semantic_digest() != pending.inputs
            || inputs.tensor_bytes() != self.requirement.input_bytes
            || result.checkpoint_identity.is_some()
            || self.signature_io.validate_inputs(&inputs).is_err()
            || self
                .signature_io
                .validate_outputs_with_resources(&outputs, resource.as_slice())
                .is_err()
            || symbols.outputs(&outputs).is_err()
            || outputs.tensor_bytes() > self.requirement.output_bytes
        {
            return ModelWorkTerminal::Failed;
        }
        let bytes = if let Some(prepared) = self.prepared_output.as_mut() {
            prepared.reset();
            for named in outputs.values() {
                if prepared.write_view(named).is_err() {
                    return ModelWorkTerminal::Failed;
                }
            }
            let Ok(bytes) = prepared.encoded() else {
                return ModelWorkTerminal::Failed;
            };
            bytes
        } else {
            result.outputs.encoded()
        };
        if bytes.len() > MODEL_INFER_MAXIMUM_BYTES as usize || bytes.len() > output.capacity() {
            return ModelWorkTerminal::Failed;
        }
        // All fallible checks precede both publications. The prepared
        // destination has room for the complete canonical descriptor.
        if let Some((_, candidate)) = staged {
            candidate.publish();
        }
        output.extend_from_slice(bytes);
        ModelWorkTerminal::Produced
    }
}
