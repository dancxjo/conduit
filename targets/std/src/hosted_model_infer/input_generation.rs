//! One preparation-owned read of an immutable, already admitted local generation.
//! Only the selected port's bytes cross into the compute invocation.
use super::*;
use conduit_ai::{ModelTensorIoRefusal, ModelTensorResource, ModelValueConstraint};
use conduit_data::{DataGenerationRefusal, PreparedTensorGenerationStore};
use std::sync::Arc;

#[derive(Debug, PartialEq, Eq)]
pub enum InputGenerationRefusal {
    AlreadyBound,
    NotPreparing,
    UnknownTensorPort,
    Storage(DataGenerationRefusal),
    ByteBound,
}

pub(super) struct InputGeneration {
    store: Arc<PreparedTensorGenerationStore>,
    port: Box<str>,
    reference: Box<[u8]>,
}

impl<A: ModelComputeAdapter> PreparedModelInfer<A> {
    /// Supply the exact retained version from a store in the preparing owner's
    /// custody. No lookup by ambient identity or fallback to another version.
    /// The binding remains required on this port until the provider is unloaded.
    pub fn with_input_generation(
        mut self,
        port: &str,
        store: Arc<PreparedTensorGenerationStore>,
        reference: &[u8],
    ) -> Result<Self, InputGenerationRefusal> {
        use InputGenerationRefusal as R;
        if self.input_generation.is_some() {
            return Err(R::AlreadyBound);
        }
        if self.next_request != 1 || !matches!(self.state, execution::InferenceState::Ready) {
            return Err(R::NotPreparing);
        }
        let Some(ModelValueConstraint::Tensor(tensor)) = self
            .model
            .signature()
            .inputs
            .get()
            .iter()
            .find(|p| p.identity.get() == port)
            .map(|p| &p.value)
        else {
            return Err(R::UnknownTensorPort);
        };
        let bytes = store.load_encoded(reference).map_err(R::Storage)?;
        if bytes.len() as u64 > tensor.constraint().maximum_bytes {
            return Err(R::ByteBound);
        }
        self.input_generation = Some(InputGeneration {
            store,
            port: port.into(),
            reference: reference.into(),
        });
        Ok(self)
    }
}

impl InputGeneration {
    pub(super) fn borrow(&self) -> Result<ModelTensorResource<'_>, ModelTensorIoRefusal> {
        Ok(ModelTensorResource {
            port: &self.port,
            encoded_reference: &self.reference,
            bytes: self
                .store
                .load_encoded(&self.reference)
                .map_err(|_| ModelTensorIoRefusal::ResourceBinding)?,
        })
    }
}
